//! Undo / save of edits, the sound library, hero names, the image (icon / HUD) list and the
//! model extractor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use dl_preview::ModelSession;
use dl_workspace::{Shared, View};
use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, State};

use super::{open_archive, physics::PhysEdit, AnimEdit, AppState, Edits, ModelEdit, TexEdit, VfxEdit, VpkResolver};

// ---- Undo -----------------------------------------------------------------------------------

/// Undo history and whether there are changes not yet saved.
#[derive(Default)]
pub struct History {
    pub undo: Mutex<Vec<(String, Edits)>>,
    pub redo: Mutex<Vec<(String, Edits)>>,
    pub dirty: Mutex<bool>,
    /// The game VPK opened by the model extractor (separate from the opened mod).
    pub extractor: Mutex<Option<Arc<Layers>>>,
    /// Extractor previews built lately (path, details, mesh), newest last.
    pub ex_cache: Mutex<Vec<(String, Arc<(dl_preview::SessionSummary, Vec<u8>)>)>>,
}

const UNDO_LEVELS: usize = 30;

fn snapshot(s: &AppState) -> Edits {
    Edits {
        voice_edits: Shared::new(s.voice_edits.lock().unwrap().clone()),
        voice_muted: Shared::new(s.voice_muted.lock().unwrap().clone()),
        vfx_edits: Shared::new(s.vfx_edits.lock().unwrap().clone()),
        tex_edits: Shared::new(s.tex_edits.lock().unwrap().clone()),
        anim_edits: Shared::new(s.anim_edits.lock().unwrap().clone()),
        clip_edits: Shared::new(s.clip_edits.lock().unwrap().clone()),
        soft_clips: Shared::new(s.soft_clips.lock().unwrap().clone()),
        clip_templates: Shared::new(s.clip_templates.lock().unwrap().clone()),
        placed_clips: Shared::new(s.placed_clips.lock().unwrap().clone()),
        model_edits: Shared::new(s.model_edits.lock().unwrap().clone()),
        phys_edits: Shared::new(s.phys_edits.lock().unwrap().clone()),
    }
}

fn restore(s: &AppState, v: Edits) {
    *s.voice_edits.lock().unwrap() = (*v.voice_edits).clone();
    *s.voice_muted.lock().unwrap() = (*v.voice_muted).clone();
    *s.vfx_edits.lock().unwrap() = (*v.vfx_edits).clone();
    *s.tex_edits.lock().unwrap() = (*v.tex_edits).clone();
    *s.anim_edits.lock().unwrap() = (*v.anim_edits).clone();
    *s.clip_edits.lock().unwrap() = (*v.clip_edits).clone();
    *s.soft_clips.lock().unwrap() = (*v.soft_clips).clone();
    *s.clip_templates.lock().unwrap() = (*v.clip_templates).clone();
    *s.placed_clips.lock().unwrap() = (*v.placed_clips).clone();
    *s.model_edits.lock().unwrap() = (*v.model_edits).clone();
    *s.phys_edits.lock().unwrap() = (*v.phys_edits).clone();
    s.preview_cache.lock().unwrap().clear();
}

fn count(s: &AppState) -> usize {
    s.voice_edits.lock().unwrap().len()
        + s.vfx_edits.lock().unwrap().len()
        + crate::select::edit_count(s.tex_edits.lock().unwrap().keys())
        + s.anim_edits.lock().unwrap().len()
        + s.clip_edits.lock().unwrap().len()
        + s.model_edits.lock().unwrap().len()
        + s.phys_edits.lock().unwrap().len()
}

#[derive(Serialize)]
pub struct EditState {
    /// Edits waiting to be packed.
    edits: usize,
    /// Changes since the last save.
    dirty: bool,
    /// What Ctrl+Z would undo next.
    undo: Option<String>,
    redo: Option<String>,
    /// A save exists for the opened VPK.
    saved: bool,
}

pub fn edit_state_of(s: &AppState) -> EditState {
    let saved = s.vpk.lock().unwrap().clone().map(|l| save_dir_for(l.top().dir_path()).join("manifest.json").is_file()).unwrap_or(false);
    EditState {
        edits: count(s),
        dirty: *s.history.dirty.lock().unwrap(),
        undo: s.history.undo.lock().unwrap().last().map(|(l, _)| l.clone()),
        redo: s.history.redo.lock().unwrap().last().map(|(l, _)| l.clone()),
        saved,
    }
}

#[tauri::command]
pub fn edit_state(state: State<AppState>) -> EditState {
    edit_state_of(&state)
}

/// Called by the UI right before an edit: remembers the edits as they are now.
#[tauri::command]
pub fn undo_checkpoint(label: String, state: State<AppState>) {
    let snap = snapshot(&state);
    let mut u = state.history.undo.lock().unwrap();
    u.push((label, snap));
    if u.len() > UNDO_LEVELS {
        u.remove(0);
    }
    state.history.redo.lock().unwrap().clear();
    *state.history.dirty.lock().unwrap() = true;
}

/// The edit after the last checkpoint failed: forget that checkpoint.
#[tauri::command]
pub fn undo_discard(state: State<AppState>) {
    state.history.undo.lock().unwrap().pop();
}

/// Put the edits back to the last checkpoint. Returns what was undone.
#[tauri::command]
pub fn undo<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Option<String> {
    let (label, snap) = state.history.undo.lock().unwrap().pop()?;
    let now = snapshot(&state);
    state.history.redo.lock().unwrap().push((label.clone(), now));
    restore(&state, snap);
    *state.history.dirty.lock().unwrap() = true;
    let _ = app.emit_to("viewer", "textures-changed", ());
    Some(label)
}

/// Do the last undone change again. Returns what it was.
#[tauri::command]
pub fn redo<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Option<String> {
    let (label, snap) = state.history.redo.lock().unwrap().pop()?;
    let now = snapshot(&state);
    state.history.undo.lock().unwrap().push((label.clone(), now));
    restore(&state, snap);
    *state.history.dirty.lock().unwrap() = true;
    let _ = app.emit_to("viewer", "textures-changed", ());
    Some(label)
}

pub fn clear_history(s: &AppState) {
    s.history.undo.lock().unwrap().clear();
    s.history.redo.lock().unwrap().clear();
    *s.history.dirty.lock().unwrap() = false;
}

// ---- Save / load ----------------------------------------------------------------------------

fn data_root() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Deadforge")
}

fn save_dir_for(vpk: &Path) -> PathBuf {
    let key = vpk.canonicalize().unwrap_or_else(|_| vpk.to_path_buf()).to_string_lossy().to_ascii_lowercase();
    // FNV-1a: stable across runs (std's hasher is not).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let stem = vpk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    data_root().join("saves").join(format!("{stem}_{h:016x}"))
}

#[derive(Serialize, Deserialize, Default)]
struct Manifest {
    vpk: String,
    voice: Vec<(String, String)>,
    muted: Vec<String>,
    vfx: Vec<(String, String, usize, usize)>,
    tex: Vec<(String, String, f32)>,
    anim: Vec<(String, String, BTreeMap<String, String>, BTreeMap<usize, bool>)>,
    clips: Vec<(String, String)>,
    soft: Vec<String>,
    templates: BTreeMap<String, String>,
    placed: BTreeMap<String, (String, String, String)>,
    /// target, source, model, files (path, blob), missing
    models: Vec<(String, String, String, Vec<(String, String)>, Vec<String>)>,
    /// Effects switched off (not recolored).
    #[serde(default)]
    vfx_hidden: Vec<String>,
    /// Tuned physics: model path, blob, settings, values left as they were.
    #[serde(default)]
    phys: Vec<(String, String, super::physics::PhysSettings, usize)>,
}

/// Write every edit of the opened VPK to disk, so nothing is lost and it can be applied later.
#[tauri::command(async)]
pub fn edits_save(state: State<AppState>) -> Result<EditState, String> {
    let layers = open_archive(&state)?;
    let dir = save_dir_for(layers.top().dir_path());
    let tmp = dir.with_extension("writing");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("blobs")).map_err(|e| e.to_string())?;
    let snap = snapshot(&state);
    let mut n = 0usize;
    let mut blob = |bytes: &[u8]| -> Result<String, String> {
        n += 1;
        let name = format!("blobs/{n}.bin");
        std::fs::write(tmp.join(&name), bytes).map_err(|e| e.to_string())?;
        Ok(name)
    };
    let mut m = Manifest { vpk: layers.top().dir_path().display().to_string(), ..Default::default() };
    for (p, b) in snap.voice_edits.iter() {
        m.voice.push((p.clone(), blob(b)?));
    }
    m.muted = snap.voice_muted.iter().cloned().collect();
    for (p, e) in snap.vfx_edits.iter() {
        m.vfx.push((p.clone(), blob(&e.bytes)?, e.changed, e.skipped));
        if e.hidden {
            m.vfx_hidden.push(p.clone());
        }
    }
    for (p, e) in snap.tex_edits.iter() {
        m.tex.push((p.clone(), blob(&e.bytes)?, e.transparent));
    }
    for (p, e) in snap.anim_edits.iter() {
        m.anim.push((p.clone(), blob(&e.bytes)?, e.swaps.clone(), e.loops.clone()));
    }
    for (p, b) in snap.clip_edits.iter() {
        m.clips.push((p.clone(), blob(b)?));
    }
    m.soft = snap.soft_clips.iter().cloned().collect();
    m.templates = (*snap.clip_templates).clone();
    m.placed = (*snap.placed_clips).clone();
    for (t, e) in snap.model_edits.iter() {
        let mut files = Vec::new();
        for (p, b) in &e.files {
            files.push((p.clone(), blob(b)?));
        }
        m.models.push((t.clone(), e.source.clone(), e.model.clone(), files, e.missing.clone()));
    }
    for (p, e) in snap.phys_edits.iter() {
        m.phys.push((p.clone(), blob(&e.bytes)?, e.settings.clone(), e.skipped));
    }
    std::fs::write(tmp.join("manifest.json"), serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
    *state.history.dirty.lock().unwrap() = false;
    Ok(edit_state_of(&state))
}

/// Bring back the edits saved for the opened VPK (they replace the current ones).
#[tauri::command(async)]
pub fn edits_load<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Result<EditState, String> {
    let layers = open_archive(&state)?;
    let dir = save_dir_for(layers.top().dir_path());
    let m: Manifest = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).map_err(|_| "nothing saved for this VPK")?)
        .map_err(|e| format!("the save is damaged: {e}"))?;
    let read = |b: &str| std::fs::read(dir.join(b)).map_err(|e| format!("{b}: {e}"));
    let mut s = Edits::default();
    for (p, b) in &m.voice {
        s.voice_edits.insert(p.clone(), read(b)?.into());
    }
    *s.voice_muted = m.muted.into_iter().collect();
    for (p, b, changed, skipped) in &m.vfx {
        s.vfx_edits.insert(p.clone(), VfxEdit { bytes: read(b)?.into(), changed: *changed, skipped: *skipped, hidden: m.vfx_hidden.contains(p) });
    }
    for (p, b, t) in &m.tex {
        s.tex_edits.insert(p.clone(), TexEdit { bytes: read(b)?.into(), transparent: *t });
    }
    for (p, b, swaps, loops) in &m.anim {
        s.anim_edits.insert(p.clone(), AnimEdit { swaps: swaps.clone(), loops: loops.clone(), bytes: read(b)?.into() });
    }
    for (p, b) in &m.clips {
        s.clip_edits.insert(p.clone(), read(b)?.into());
    }
    *s.soft_clips = m.soft.into_iter().collect();
    *s.clip_templates = m.templates;
    *s.placed_clips = m.placed;
    for (t, source, model, files, missing) in &m.models {
        let mut f = BTreeMap::new();
        for (p, b) in files {
            f.insert(p.clone(), read(b)?.into());
        }
        s.model_edits.insert(t.clone(), ModelEdit { source: source.clone(), model: model.clone(), files: f, missing: missing.clone() });
    }
    for (p, b, settings, skipped) in &m.phys {
        s.phys_edits.insert(p.clone(), PhysEdit { bytes: read(b)?.into(), settings: settings.clone(), skipped: *skipped });
    }
    let before = snapshot(&state);
    state.history.undo.lock().unwrap().push(("load saved changes".into(), before));
    restore(&state, s);
    *state.history.dirty.lock().unwrap() = false;
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(edit_state_of(&state))
}

// ---- Sound library --------------------------------------------------------------------------

fn sounds_root() -> Result<PathBuf, String> {
    let d = data_root().join("sounds");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// A path inside the library from a relative one, refusing anything that climbs out.
fn in_library(rel: &str) -> Result<PathBuf, String> {
    let root = sounds_root()?;
    let mut p = root.clone();
    for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
        if part == ".." || part == "." || part.contains(':') {
            return Err("bad path".into());
        }
        p.push(part);
    }
    Ok(p)
}

#[derive(Serialize)]
pub struct SoundEntry {
    /// Relative to the library, with `/`.
    path: String,
    name: String,
    dir: bool,
    size: u64,
}

#[derive(Serialize)]
pub struct SoundLibrary {
    root: String,
    entries: Vec<SoundEntry>,
}

const AUDIO_EXT: [&str; 7] = ["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus"];

fn walk(root: &Path, dir: &Path, out: &mut Vec<SoundEntry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| e.file_name().to_ascii_lowercase());
    for e in items {
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            out.push(SoundEntry { path: rel, name, dir: true, size: 0 });
            walk(root, &p, out);
        } else {
            let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if AUDIO_EXT.contains(&ext.as_str()) {
                out.push(SoundEntry { path: rel, name, dir: false, size: e.metadata().map(|m| m.len()).unwrap_or(0) });
            }
        }
    }
}

#[tauri::command]
pub fn sounds_list() -> Result<SoundLibrary, String> {
    let root = sounds_root()?;
    let mut entries = Vec::new();
    walk(&root, &root, &mut entries);
    Ok(SoundLibrary { root: root.display().to_string(), entries })
}

#[tauri::command]
pub fn sounds_mkdir(path: String) -> Result<(), String> {
    std::fs::create_dir_all(in_library(&path)?).map_err(|e| e.to_string())
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap()
}

/// Copy files from disk into a library folder.
#[tauri::command]
pub fn sounds_import(dir: String, paths: Vec<String>) -> Result<usize, String> {
    let d = in_library(&dir)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let mut n = 0;
    for p in paths {
        let src = Path::new(&p);
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        std::fs::copy(src, free_name(&d, &name)).map_err(|e| format!("{p}: {e}"))?;
        n += 1;
    }
    Ok(n)
}

/// A file dropped from the desktop: its bytes, with `x-name` and `x-dir` (library folder) headers.
#[tauri::command]
pub fn sounds_add(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let name = h("x-name").map(|n| percent_decode(&n)).unwrap_or_else(|| "sound.mp3".into());
    let name: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let dir = in_library(&h("x-dir").map(|n| percent_decode(&n)).unwrap_or_default())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = name.trim().trim_matches('.').to_string();
    let out = free_name(&dir, if name.is_empty() { "sound.mp3" } else { &name });
    std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    Ok(out.display().to_string())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
pub fn sounds_delete(path: String) -> Result<(), String> {
    let p = in_library(&path)?;
    if p == sounds_root()? {
        return Err("cannot delete the library itself".into());
    }
    if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }.map_err(|e| e.to_string())
}

/// Move a sound or folder into another folder ("" = the top).
#[tauri::command]
pub fn sounds_move(path: String, to_dir: String) -> Result<(), String> {
    let from = in_library(&path)?;
    let dir = in_library(&to_dir)?;
    if dir.starts_with(&from) {
        return Err("cannot move a folder into itself".into());
    }
    let name = from.file_name().ok_or("bad path")?.to_string_lossy().into_owned();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::rename(&from, free_name(&dir, &name)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sounds_rename(path: String, name: String) -> Result<(), String> {
    let from = in_library(&path)?;
    let name: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    if name.trim().trim_matches('.').is_empty() {
        return Err("empty name".into());
    }
    let to = from.parent().ok_or("bad path")?.join(name.trim());
    if to.exists() {
        return Err("that name is taken".into());
    }
    std::fs::rename(&from, &to).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sounds_read(path: String) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(std::fs::read(in_library(&path)?).map_err(|e| e.to_string())?))
}

// ---- Hero names -----------------------------------------------------------------------------

pub fn game_pak() -> Option<PathBuf> {
    dl_game::GameInstall::discover().ok().map(|g| g.game_vpk())
}

/// Hero code names (`astro`) -> their names in game (`Holliday`), from the game's own text.
#[tauri::command(async)]
pub fn hero_names(state: State<AppState>) -> BTreeMap<String, String> {
    let citadel = state
        .vpk
        .lock()
        .unwrap()
        .clone()
        .and_then(|l| l.base().and_then(|b| b.dir_path().parent().map(|p| p.to_path_buf())))
        .or_else(|| game_pak().and_then(|p| p.parent().map(|p| p.to_path_buf())));
    let Some(c) = citadel else { return BTreeMap::new() };
    let l = &dl_data::newest().paths.localization;
    let f = c.join(&l.hero_names).join(&l.hero_names_english);
    std::fs::read(f).map(|b| names_in(&b)).unwrap_or_default()
}

/// Hero code names -> names: the tokens the game stores as `hero_<code>`, case ignored, the last value winning.
fn names_in(file: &[u8]) -> BTreeMap<String, String> {
    let Ok(f) = s2_loc::LocFile::parse(file, &s2_loc::Options::default()) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    for t in f.tokens() {
        let name = t.name.to_ascii_lowercase();
        let Some(code) = name.strip_prefix("hero_") else { continue };
        if !code.contains(':') && !code.ends_with("_search") && !code.ends_with("_sort") && !t.value.is_empty() {
            out.insert(code.to_string(), t.value.into_owned());
        }
    }
    out
}

// ---- Images (icons, HUD) --------------------------------------------------------------------

#[derive(Serialize)]
pub struct ImageEntry {
    path: String,
    size: u64,
    /// `mod` when the opened VPK has it.
    origin: String,
    edited: bool,
}

/// Panorama images (`.vtex_c`) under `prefix` in the opened VPK and the game.
#[tauri::command(async)]
pub fn image_list(prefix: String, state: State<AppState>) -> Result<Vec<ImageEntry>, String> {
    let layers = open_archive(&state)?;
    let edited = state.tex_edits.lock().unwrap();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut add = |v: &VpkArchive, origin: &str| {
        for e in v.entries() {
            if e.path().starts_with(&prefix) && e.path().ends_with(".vtex_c") && seen.insert(e.path().to_owned()) {
                out.push(ImageEntry { path: e.path().to_owned(), size: e.size(), origin: origin.into(), edited: edited.contains_key(e.path()) });
            }
        }
    };
    add(layers.top(), if layers.opened_game() { "game" } else { "mod" });
    if let Some(b) = layers.base() {
        add(b, "game");
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

// ---- Model extractor ------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ExtractorInfo {
    path: String,
    models: usize,
}

pub fn extractor(state: &AppState) -> Result<Arc<Layers>, String> {
    state.history.extractor.lock().unwrap().clone().ok_or_else(|| "the game files are not open".into())
}

/// Open the game's `pak01_dir.vpk` for the extractor (`path`, or found on its own).
#[tauri::command(async)]
pub fn extractor_open(path: Option<String>, state: State<AppState>) -> Result<ExtractorInfo, String> {
    let p = match path.filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => game_pak().ok_or("Deadlock was not found: pick its game/citadel/pak01_dir.vpk")?,
    };
    let v = VpkArchive::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let models = v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).count();
    *state.history.extractor.lock().unwrap() = Some(Arc::new(Layers::new(v, None)));
    Ok(ExtractorInfo { path: p.display().to_string(), models })
}

#[derive(Serialize)]
pub struct ModelEntry {
    path: String,
    size: u64,
}

#[tauri::command(async)]
pub fn extractor_models(state: State<AppState>) -> Result<Vec<ModelEntry>, String> {
    let l = extractor(&state)?;
    let mut out: Vec<ModelEntry> =
        l.top().entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).map(|e| ModelEntry { path: e.path().to_owned(), size: e.size() }).collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[derive(Serialize)]
pub struct ExtractResult {
    path: String,
    ok: bool,
    files: Vec<String>,
    error: Option<String>,
}

/// Save models out of the game: as `.glb` (mesh, skeleton and textures, for 3D programs)
/// and/or as the raw compiled files (the model and everything it uses).
#[tauri::command(async)]
pub fn extractor_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    paths: Vec<String>,
    out_dir: String,
    glb: bool,
    raw: bool,
    state: State<AppState>,
) -> Result<Vec<ExtractResult>, String> {
    let l = extractor(&state)?;
    let out = PathBuf::from(&out_dir);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let _ = app.emit("extract-progress", (i, paths.len(), path.clone()));
        let mut files = Vec::new();
        let r: Result<(), String> = (|| {
            let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vmdl_c").to_string();
            if glb {
                let bytes = l.read(path).map_err(|e| e.to_string())?;
                let src = VpkResolver(View::new(l.clone()));
                let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
                let g = s.glb(&src, 2048).map_err(|e| e.to_string())?;
                let f = out.join(format!("{stem}.glb"));
                std::fs::write(&f, g).map_err(|e| e.to_string())?;
                files.push(f.display().to_string());
            }
            if raw {
                let g = dl_vfx::model_swap::gather(path, path, |p| l.read(p).ok())?;
                let base = out.join(format!("{stem}_files"));
                for (p, b) in &g.files {
                    // A path from inside the game files must stay inside the output folder.
                    if p.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) || p.starts_with('/') || p.starts_with('\\') {
                        continue;
                    }
                    let f = base.join(p);
                    if let Some(d) = f.parent() {
                        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(&f, b).map_err(|e| e.to_string())?;
                }
                files.push(base.display().to_string());
            }
            Ok(())
        })();
        results.push(ExtractResult { path: path.clone(), ok: r.is_ok(), files, error: r.err() });
    }
    let _ = app.emit("extract-progress", (paths.len(), paths.len(), String::new()));
    Ok(results)
}

fn ex_prepared(state: &AppState, path: &str) -> Result<Arc<(dl_preview::SessionSummary, Vec<u8>)>, String> {
    {
        let c = state.history.ex_cache.lock().unwrap();
        if let Some((_, p)) = c.iter().find(|(k, _)| k == path) {
            return Ok(p.clone());
        }
    }
    let l = extractor(state)?;
    let p = Arc::new(match state.cache.model(path, &l, &|_| false) {
        Some(kept) => kept,
        None => {
            let bytes = l.read(path).map_err(|e| format!("{path}: {e}"))?;
            let src = VpkResolver(View::new(l.clone()));
            let s = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
            let summary = s.summary(&src);
            let glb = s.glb(&src, 1024).map_err(|e| e.to_string())?;
            (summary, glb)
        }
    });
    let mut c = state.history.ex_cache.lock().unwrap();
    c.retain(|(k, _)| k != path);
    c.push((path.to_string(), p.clone()));
    while c.len() > 6 {
        c.remove(0);
    }
    Ok(p)
}

/// Details of a game model for the extractor's preview (stats, materials, animations).
#[tauri::command(async)]
pub fn extractor_preview(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    Ok(ex_prepared(&state, &path)?.0.clone())
}

/// The game model's textured mesh, for the extractor's 3D preview.
#[tauri::command(async)]
pub fn extractor_glb(path: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(ex_prepared(&state, &path)?.1.clone()))
}

/// A texture (or a material's color texture) from the game files, as a PNG data URL.
/// Empty when the file is not there (hero portraits that don't exist, for example).
#[tauri::command(async)]
pub fn extractor_image(path: String, max: Option<u32>, state: State<AppState>) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let l = extractor(&state)?;
    let max = max.unwrap_or(256);
    if max <= 256 {
        if let Some((_, url)) = state.cache.picture(&path, &l, &|_| false) {
            return Ok(url);
        }
    }
    let Ok(mut bytes) = l.read(&path) else { return Ok(String::new()) };
    if path.ends_with(".vmat_c") {
        let tex = super::material_color_texture(&bytes).ok_or("no color texture")?;
        bytes = l.read(&tex).map_err(|e| e.to_string())?;
    }
    let png = if crate::cache::opaque(&path) { dl_preview::texture_to_png_opaque } else { dl_preview::texture_to_png };
    let p = png(&bytes, max).map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(&p.png)))
}

/// Changes not saved yet.
pub fn is_dirty(state: &tauri::State<crate::AppState>) -> bool {
    *state.history.dirty.lock().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_names_are_the_tokens_of_the_name_file() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Language\"\t\"english\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// \"hero_fake:n\" \"Nobody\"\r\n\t\t\"hero_Astro:n\" \"Holliday\"\r\n\t\t\"hero_astro_search:n\" \"Holliday\"\r\n\t\t\"hero_bull:n\"\r\n\t\t\t\"Ab\\\"rams\"\r\n\t\t\"hero_empty:n\" \"\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "Ab\"rams".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
        assert!(names_in(b"\"lang\" {").is_empty());
    }

    #[test]
    fn hero_names_are_the_stored_tokens_last_one_winning() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_astro:n\" \"Old\"\r\n\t\t\"HERO_ASTRO:n\" \"Holliday\"\r\n\t\t\"hero_bull\" \"A\\tb\"\r\n\t\t\"hero_bull:f\" \"Not a name\"\r\n\t\t\"Steam_RP_hero_bull\" \"Playing\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "A\\tb".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
    }
}
