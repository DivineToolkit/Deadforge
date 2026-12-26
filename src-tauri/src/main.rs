// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};

mod ability_data;
mod anim_graphs;
mod anim_models;
mod backups;
mod cache;
#[cfg(test)]
mod command_golden;
#[cfg(test)]
mod creator_tests;
mod effect;
mod effect_copy;
mod effect_edit;
mod effect_names;
mod extra;
#[cfg(test)]
mod golden;
#[cfg(test)]
mod install_tests;

mod modzip;
mod moves;
mod packing;
mod panorama;
mod particle_edit;
mod phys_add;
mod physics;
mod saves;
mod select;
mod stock;
mod torn;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use dl_preview::ModelSession;
use dl_voice::{EventsMap, Facet, Facets, VoiceFilter, VoiceIndex, VoiceLine};
use dl_workspace::{Blob, Kind, Shared, View};
use effect_names::Omit;
use particle_edit::{Recolor, VfxEdit};
use s2_vpk::{write_vpk, Layers, Origin, VpkArchive, VpkEntry};
use serde::Serialize;
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

/// Max rows sent to the UI per query. Deadlock's pak01 has a very large file
/// count, so the UI shows a window of results and relies on search to narrow.
const MAX_ROWS: usize = 2000;

#[derive(Default)]
struct AppState {
    /// `Arc` so slow commands can clone the handle and release the lock while they work.
    /// The opened (mod) VPK with the game VPK underneath it, if one was found.
    vpk: Mutex<Option<Arc<Layers>>>,
    /// The model currently open in the viewer window.
    session: Mutex<Option<Arc<Prepared>>>,
    /// Models built ahead of time (or shown before), so the viewer opens them at once.
    preview_cache: Mutex<Vec<(String, Arc<Prepared>)>>,
    /// Models being built right now (so two asks don't build one twice).
    preview_building: Mutex<std::collections::BTreeSet<String>>,
    /// Model the viewer window should show when it starts.
    viewer_target: Mutex<Option<String>>,
    /// Voiceline index of the open VPK (built on first use).
    voice: Mutex<Option<Arc<VoiceIndex>>>,
    /// Every hero's events (before narrowing to the mod's heroes).
    voice_full: Mutex<Option<Arc<VoiceIndex>>>,
    /// Which events files name each clip (built on the first voice edit).
    voice_events_map: Mutex<Option<(Arc<Layers>, Arc<EventsMap>)>>,
    /// The clip files of each skeleton (built when the animation page first asks).
    clip_files: Mutex<Option<(Arc<Layers>, Arc<ClipFiles>)>>,
    /// What the models of heroes and their helpers name (built when an animation page or a model first asks).
    anim_models: Mutex<Option<(Arc<Layers>, Arc<anim_models::AnimModels>)>>,
    /// The animation graphs of every hero (built when the Animations page first asks).
    anim_graphs: Mutex<Option<(Arc<Layers>, Arc<anim_graphs::AnimGraphs>)>>,
    /// Heroes the user chose for the voice list (`None` = use the detected ones).
    voice_scope: Mutex<Option<Vec<String>>>,
    /// Every edit of the opened mod, kept in memory until packed. One lock, so a snapshot of the
    /// edits is never torn between two kinds.
    store: Mutex<Edits>,
    /// Which mod is open, counted up under the store's lock when one is opened.
    mod_no: std::sync::atomic::AtomicU64,
    select: select::Cached,
    /// A clip the viewer window should play once its model is loaded.
    viewer_clip: Mutex<Option<String>>,
    /// Undo history, unsaved-changes flag and the extractor's game VPK.
    history: extra::History,
    /// Pictures and models of the game kept on disk, when the user wants that.
    cache: Arc<cache::Cache>,
    /// The page holds changes it has not applied yet (sliders).
    page_pending: std::sync::atomic::AtomicBool,
    /// Files in the addons folder this app backed up or wrote since it started.
    packed: Mutex<std::collections::HashMap<std::path::PathBuf, Packed>>,
    /// The opened file, while the edits lie on the backup of it and not on the pack that is there now.
    replaced: Mutex<Option<backups::Replaced>>,
    /// Held by a command that moves or replaces the opened file or its save.
    files: Mutex<()>,
    /// What is in the packs of the addons folder and their backups, for each state of a file.
    contents: Mutex<std::collections::HashMap<std::path::PathBuf, (Stamp, Option<String>)>>,
    /// The Effects page's effect.
    effect: effect::Playing,
    /// The effect files being edited.
    effect_edit: effect_edit::Editing,
    /// Run once where a command is about to write, or a save has written.
    #[cfg(test)]
    meanwhile: Mutex<Option<Meanwhile>>,
}

#[cfg(test)]
type Meanwhile = Box<dyn FnOnce(&AppState) + Send>;

/// What a creator is told of an edit that ended after its mod was left.
const LEFT: &str = "This change was not finished when you opened a mod, so it was dropped. Nothing was put into the mod you have open now.";

impl AppState {
    /// The edits as they are now; the lock is let go at once.
    fn edits(&self) -> Edits {
        held(&self.store).clone()
    }

    /// The number of the opened mod: what a command takes first, and gives back when it writes.
    fn mod_no(&self) -> u64 {
        self.mod_no.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The edits to write to, while mod number `of` is still the open one.
    fn edits_of(&self, of: u64) -> Result<std::sync::MutexGuard<'_, Edits>, String> {
        #[cfg(test)]
        self.let_happen();
        let g = held(&self.store);
        if self.mod_no() == of {
            Ok(g)
        } else {
            Err(LEFT.into())
        }
    }

    /// The number of the opened mod, its files and its edits, of one moment.
    fn now(&self) -> Result<(u64, Arc<Layers>, Edits), String> {
        let g = held(&self.store);
        let layers = held(&self.vpk).clone().ok_or("no VPK open")?;
        Ok((self.mod_no(), layers, g.clone()))
    }

    #[cfg(test)]
    fn let_happen(&self) {
        let f = held(&self.meanwhile).take();
        if let Some(f) = f {
            f(self);
        }
    }
}

/// Every edit of the opened mod. A clone shares every map, so an undo step costs a few pointers;
/// a map is copied when it is first changed after a clone.
#[derive(Clone, Default)]
struct Edits {
    /// Clips the user replaced: `.vsnd_c` path -> the new compiled file.
    voice_edits: Shared<std::collections::BTreeMap<String, Blob>>,
    /// The edits above that are silence (muted), not the user's own audio.
    voice_muted: Shared<std::collections::BTreeSet<String>>,
    /// Sound event files whose `vsnd_duration` follows the edited clips: `.vsndevts_c` path -> the rebuilt file.
    voice_events: Shared<std::collections::BTreeMap<String, Blob>>,
    /// Recolored particle files: `.vpcf_c` path -> the new file and how many colors changed.
    vfx_edits: Shared<std::collections::BTreeMap<String, VfxEdit>>,
    /// Textures given a new alpha or picture, hero titles and name files: path -> the rebuilt file
    /// and how much of it is see-through.
    tex_edits: Shared<std::collections::BTreeMap<String, TexEdit>>,
    /// Materials rewritten by an alpha patch: `.vmat_c` path -> the new file and the texture edits made with it.
    mat_edits: Shared<std::collections::BTreeMap<String, MatEdit>>,
    /// Animation graph variations with swapped clips: graph path -> swaps (original clip -> new
    /// clip) and the rebuilt file.
    anim_edits: Shared<std::collections::BTreeMap<String, AnimEdit>>,
    /// Clips re-encoded with their neck turn spread out, placed copies and the camera repair:
    /// path -> new file.
    clip_edits: Shared<std::collections::BTreeMap<String, Blob>>,
    /// Which of `clip_edits` have their neck twist softened.
    soft_clips: Shared<std::collections::BTreeSet<String>>,
    /// Old-format animations turned into clips: `.vnmclip_c` path -> their name in the model.
    converted: Shared<std::collections::BTreeMap<String, String>>,
    /// Copies of clips moved to where a slot's own clip stands: copy `.vnmclip_c`
    /// path -> (source clip `_c` path, slot clip `_c` path, skeleton).
    placed_clips: Shared<std::collections::BTreeMap<String, (String, String, String)>>,
    /// Replaced models: target `.vmdl_c` path -> the new model and the files it brings along.
    model_edits: Shared<std::collections::BTreeMap<String, ModelEdit>>,
    /// Models with tuned physics: `.vmdl_c` path -> the rebuilt model and its settings.
    phys_edits: Shared<std::collections::BTreeMap<String, physics::PhysEdit>>,
    /// The game's ability data with other effects named in it: its path -> the rebuilt file and the names.
    data_edits: Shared<std::collections::BTreeMap<String, ability_data::DataEdit>>,
    /// Which loaded save they go on from; 0 = none. An undo step keeps its own.
    line: u64,
}

impl Edits {
    /// Every map is the very one `other` holds, so nothing was written between the two.
    fn same_as(&self, other: &Edits) -> bool {
        Shared::ptr_eq(&self.voice_edits, &other.voice_edits)
            && Shared::ptr_eq(&self.voice_muted, &other.voice_muted)
            && Shared::ptr_eq(&self.voice_events, &other.voice_events)
            && Shared::ptr_eq(&self.vfx_edits, &other.vfx_edits)
            && Shared::ptr_eq(&self.tex_edits, &other.tex_edits)
            && Shared::ptr_eq(&self.mat_edits, &other.mat_edits)
            && Shared::ptr_eq(&self.anim_edits, &other.anim_edits)
            && Shared::ptr_eq(&self.clip_edits, &other.clip_edits)
            && Shared::ptr_eq(&self.soft_clips, &other.soft_clips)
            && Shared::ptr_eq(&self.converted, &other.converted)
            && Shared::ptr_eq(&self.placed_clips, &other.placed_clips)
            && Shared::ptr_eq(&self.model_edits, &other.model_edits)
            && Shared::ptr_eq(&self.phys_edits, &other.phys_edits)
            && Shared::ptr_eq(&self.data_edits, &other.data_edits)
    }
}

#[derive(Clone)]
struct ModelEdit {
    /// Where the new model came from (a VPK or a `.vmdl_c` on disk) and its path there.
    source: String,
    model: String,
    /// Path -> bytes, the new model under the target path included.
    files: std::collections::BTreeMap<String, Blob>,
    /// Files the new model names that neither the source nor the opened mod / game has.
    missing: Vec<String>,
}

#[derive(Clone)]
struct AnimEdit {
    swaps: std::collections::BTreeMap<String, String>,
    /// Data slot -> loop it (true) or play once and hold (false), when the user changed it.
    loops: std::collections::BTreeMap<usize, bool>,
    bytes: Blob,
}

#[derive(Clone)]
struct TexEdit {
    bytes: Blob,
    transparent: f32,
    /// The image file its colours come from.
    picture: Option<Blob>,
    /// A PNG's transparency was put into it.
    alpha: bool,
    /// Every material whose picture belongs in it -> that material's colour texture, which may be this one.
    given: std::collections::BTreeMap<String, String>,
}

impl TexEdit {
    fn new(bytes: Blob, transparent: f32) -> Self {
        Self { bytes, transparent, picture: None, alpha: false, given: Default::default() }
    }

    /// Whether the picture in the texture at `path` is that of `material`. A save from before `given` does not say.
    fn shows(&self, path: &str, material: &str) -> bool {
        self.given.is_empty() || self.given.contains_key(material) || self.given.values().any(|t| t == path)
    }
}

/// Puts the picture of `material`, whose colour texture is `main`, in the texture at `path`.
fn give(e: &mut Edits, material: &str, main: &str, path: String, mut x: TexEdit) {
    x.given = e.tex_edits.get(&path).map(|old| old.given.clone()).unwrap_or_default();
    // What was the texture's own picture is written over.
    x.given.retain(|_, t| *t != path);
    x.given.insert(material.to_owned(), main.to_owned());
    e.tex_edits.insert(path, x);
}

/// A material and the texture edits that go with it: reverting or dropping one drops them all.
#[derive(Clone)]
struct MatEdit {
    bytes: Blob,
    textures: std::collections::BTreeSet<String>,
}

/// Lets the model exporter find materials and textures: the files as they are now, every edit included.
struct VpkResolver(View);

impl dl_preview::FileResolver for VpkResolver {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        self.0.current(path).ok().map(Vec::from)
    }
}

impl dl_preview::ResourceSource for VpkResolver {
    fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
        self.0.list_files(dir, suffix)
    }
    fn contains(&self, path: &str) -> bool {
        self.0.contains(path)
    }
}

/// A lock that a panic elsewhere left poisoned still holds whole maps.
fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The bytes of every entry of one edit map.
fn files<T>(m: &std::collections::BTreeMap<String, T>, bytes: impl Fn(&T) -> &Blob) -> Vec<(String, Blob)> {
    m.iter().map(|(p, e)| (p.clone(), bytes(e).clone())).collect()
}

/// The opened mod over the game with every edit on top, in the order a pack applies them.
fn view(state: &AppState) -> Result<View, String> {
    let layers = held(&state.vpk).clone().ok_or_else(|| "no VPK open".to_string())?;
    Ok(view_of(layers, &state.edits()))
}

/// `layers` with the edits `e` on top.
fn view_of(layers: Arc<Layers>, e: &Edits) -> View {
    let models: Vec<(String, Blob)> = e.model_edits.values().flat_map(|m| m.files.clone()).collect();
    View::new(layers)
        .with(Kind::Voice, files(&e.voice_edits, |b| b))
        .with(Kind::Voice, files(&e.voice_events, |b| b))
        .with(Kind::Particle, files(&e.vfx_edits, |x| &x.bytes))
        .with(Kind::ModelSwap, models)
        .with(Kind::Texture, files(&e.tex_edits, |x| &x.bytes))
        .with(Kind::Texture, files(&e.mat_edits, |x| &x.bytes))
        .with(Kind::Graph, files(&e.anim_edits, |x| &x.bytes))
        .with(Kind::Clip, files(&e.clip_edits, |b| b))
        .with(Kind::Physics, files(&e.phys_edits, |x| &x.bytes))
        .with(Kind::Script, files(&e.data_edits, |x| &x.bytes))
}

fn open_session(state: &State<AppState>) -> Result<Arc<Prepared>, String> {
    state.session.lock().unwrap().clone().ok_or_else(|| "no model open".to_string())
}

fn open_archive(state: &State<AppState>) -> Result<Arc<Layers>, String> {
    state.vpk.lock().unwrap().clone().ok_or_else(|| "no VPK open".to_string())
}

#[derive(Serialize)]
struct EntryInfo {
    path: String,
    size: u64,
    ext: String,
    /// `mod` (in the opened VPK) or `game` (filled in from the game VPK).
    origin: String,
}

fn entry_info(origin: Origin, e: VpkEntry<'_>) -> EntryInfo {
    EntryInfo { path: e.path().to_owned(), size: e.size(), ext: e.extension().to_string(), origin: origin.as_str().to_string() }
}

/// What is stacked: the opened VPK and the game VPK under it.
#[derive(Serialize)]
struct LayerInfo {
    mod_path: String,
    mod_files: usize,
    game_path: Option<String>,
    /// Files only the game VPK has (what gets filled in).
    game_files: usize,
}

fn layer_info(l: &Layers) -> LayerInfo {
    let (mod_files, game_files) = l.counts();
    LayerInfo { mod_path: l.top().dir_path().display().to_string(), mod_files, game_path: l.base().map(|b| b.dir_path().display().to_string()), game_files }
}

#[derive(Serialize)]
struct SearchResult {
    total_files: usize,
    /// Files that match, of the asked types.
    matches: usize,
    /// How many files of each extension match, whatever types were asked for.
    exts: std::collections::BTreeMap<String, usize>,
    rows: Vec<EntryInfo>,
    layers: LayerInfo,
}

fn to_result(layers: &Layers, query: &str) -> SearchResult {
    to_result_with(layers, query, None, false)
}

/// Files whose path holds every word of `query`, of the types `exts`. `game` = the game's own files too, not only the opened mod's.
fn to_result_with(layers: &Layers, query: &str, exts: Option<&[String]>, game: bool) -> SearchResult {
    let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    // The longest word finds the fewest files.
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    let first = words.first().cloned().unwrap_or_default();
    let mut r = SearchResult { total_files: 0, matches: 0, exts: Default::default(), rows: Vec::new(), layers: layer_info(layers) };
    let mut take = |origin: Origin, e: VpkEntry<'_>| {
        if words.len() > 1 {
            let path = e.path().to_lowercase();
            if !words[1..].iter().all(|w| path.contains(w)) {
                return;
            }
        }
        let ext = e.extension();
        match r.exts.get_mut(ext) {
            Some(n) => *n += 1,
            None => drop(r.exts.insert(ext.to_string(), 1)),
        }
        if exts.is_some_and(|x| !x.iter().any(|x| x == ext)) {
            return;
        }
        r.matches += 1;
        if r.rows.len() < MAX_ROWS {
            r.rows.push(entry_info(origin, e));
        }
    };
    if game && layers.has_base() {
        layers.search(&first).for_each(|(o, e)| take(o, e));
        r.total_files = layers.total();
    } else {
        layers.top().search(&first).for_each(|e| take(Origin::Mod, e));
        r.total_files = layers.top().entries().len();
    }
    r
}

#[derive(Serialize)]
struct FolderRow {
    name: String,
    file_count: usize,
}

#[derive(Serialize)]
struct DirResult {
    folders: Vec<FolderRow>,
    files: Vec<EntryInfo>,
}

/// One folder level, for the tree / file list.
#[tauri::command]
fn list_dir(dir: String, game: Option<bool>, state: State<AppState>) -> Result<DirResult, String> {
    let guard = state.vpk.lock().unwrap();
    let vpk = guard.as_ref().ok_or("no VPK open")?;
    if game == Some(true) && vpk.has_base() {
        let l = vpk.read_dir(&dir);
        return Ok(DirResult {
            folders: l.folders.into_iter().map(|f| FolderRow { name: f.name, file_count: f.file_count }).collect(),
            files: l.files.into_iter().map(|(o, e)| entry_info(o, e)).collect(),
        });
    }
    let listing = vpk.top().read_dir(&dir); // the opened VPK only, not the game fill-in
    Ok(DirResult {
        folders: listing.folders.into_iter().map(|f| FolderRow { name: f.name, file_count: f.file_count }).collect(),
        files: listing.files.into_iter().map(|e| entry_info(Origin::Mod, e)).collect(),
    })
}

#[derive(Serialize)]
struct TexturePreview {
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
    data_url: String,
    /// Sprite-sheet frames, when the texture is cut into frames (particle textures).
    sheet: Option<Vec<dl_preview::SheetSequence>>,
}

/// Decode a `.vtex_c` from the open VPK into a PNG data URL for the preview pane.
/// `async` so decoding runs on a worker thread, not the UI thread.
#[tauri::command(async)]
fn preview_texture(path: String, max_dim: Option<u32>, opaque: Option<bool>, state: State<AppState>) -> Result<TexturePreview, String> {
    let v = view(&state)?;
    if max_dim.is_some_and(|m| m <= 256) && opaque.unwrap_or(false) == cache::opaque(&path) {
        if let Some((m, data_url)) = state.cache.picture(&path, v.layers(), &|p| edited(&v, p)) {
            return Ok(TexturePreview { width: m.0, height: m.1, source_width: m.2, source_height: m.3, data_url, sheet: m.4 });
        }
    }
    let mut bytes = v.current(&path).map_err(|e| e.to_string())?;
    // A material (a ground decal's): show its color texture.
    if path.ends_with(".vmat_c") {
        let tex = material_color_texture(&bytes).ok_or_else(|| format!("{path}: no color texture in this material"))?;
        bytes = v.current(&tex).map_err(|e| format!("{tex}: {e}"))?;
    }
    let png = if opaque == Some(true) { dl_preview::texture_to_png_opaque } else { dl_preview::texture_to_png };
    let p = png(&bytes, max_dim.unwrap_or(2048)).map_err(|e| format!("{path}: {e} ({} bytes)", bytes.len()))?;
    Ok(TexturePreview {
        width: p.width,
        height: p.height,
        source_width: p.source_width,
        source_height: p.source_height,
        data_url: format!("data:image/png;base64,{}", STANDARD.encode(&p.png)),
        sheet: dl_preview::sprite_sheet(&bytes),
    })
}

/// The color texture (`g_tColor`, else the first texture) of a compiled material, as a `.vtex_c` path.
/// Every texture of a material that holds its main picture: the color texture and the copies
/// the toon shader samples too (`g_tNprTransmissiveColor`). Engine defaults are left out.
fn material_picture_textures(vmat_c: &[u8]) -> Vec<String> {
    let Some(main) = material_color_texture(vmat_c) else { return vec![] };
    let mut out = vec![main];
    let Some(v) = material_json(vmat_c) else { return out };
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

// Materials are read on the cache's worker threads too, so each decode gets the lower limit.
fn material_json(vmat_c: &[u8]) -> Option<serde_json::Value> {
    dl_vfx::data_json(vmat_c, Some(dl_vfx::PARALLEL_MAX_HEAP)).ok()
}

fn material_color_texture(vmat_c: &[u8]) -> Option<String> {
    let (v, k) = (material_json(vmat_c)?, &dl_data::newest().keys.material);
    let params = v.get(&k.textures)?.as_array()?;
    let pick =
        params.iter().find(|p| p.get(&k.name).and_then(|n| n.as_str()).map(|n| n.starts_with(k.color.as_str())).unwrap_or(false)).or_else(|| params.first())?;
    let t = pick.get(&k.value)?.as_str()?;
    Some(if t.ends_with("_c") { t.to_string() } else { format!("{t}_c") })
}

#[derive(Serialize)]
struct TexAlpha {
    /// The `.vtex_c` that changed (a material's color texture when a `.vmat_c` was given).
    texture: String,
    /// The material's outline mask, when it was rebuilt too.
    outline: Option<String>,
    width: u32,
    height: u32,
    png_width: u32,
    png_height: u32,
    /// Share of the texture that is now see-through, 0..1.
    transparent: f32,
    /// Every file written: textures, and the material when it changed.
    written: Vec<String>,
}

/// Every material of the mod, the game and the edits, as it is now and as it was before any texture edit.
fn material_versions(v: &View) -> impl Iterator<Item = (String, Blob)> + '_ {
    let mut paths: std::collections::BTreeSet<String> = v.layers().entries().map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".vmat_c")).collect();
    paths.extend(v.edits().into_keys().filter(|p| p.ends_with(".vmat_c")));
    let versions = move |p: String| {
        let mut out: Vec<Blob> = vec![];
        let reads = if v.is_edited(&p) { vec![v.original(&p), v.below(Kind::Texture, &p), v.current(&p)] } else { vec![v.original(&p)] };
        for b in reads.into_iter().flatten() {
            if !out.contains(&b) {
                out.push(b);
            }
        }
        out.into_iter().map(move |b| (p.clone(), b))
    };
    paths.into_iter().flat_map(versions)
}

/// Which materials name `texture` (a `.vtex` reference), now or before any texture edit.
fn material_users(v: &View, texture: &str) -> dl_preview::TextureUse {
    dl_preview::texture_users(material_versions(v), texture)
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

/// The refusal of a transparency given to `texture` while materials read its alpha as something else. `by` is the
/// material it was given through, when it was not given by path.
fn opaque_users_refusal(v: &View, texture: &str, by: Option<&str>) -> Option<String> {
    use dl_preview::AlphaUse;
    let mut users = dl_preview::opaque_color_users(material_versions(v), texture.strip_suffix("_c").unwrap_or(texture));
    users.retain(|(p, _)| Some(p.as_str()) != by);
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

/// The alpha patch of the material at `path`, read from `v`, the view of the store `e`.
fn material_patch(v: &View, e: &Edits, path: &str, input: dl_preview::ColorInput<'_>, outline: bool) -> Result<dl_preview::MaterialPatch, String> {
    let m = v.below(Kind::Texture, path).map_err(|e| e.to_string())?;
    let read = |p: &str| v.below(Kind::Texture, p).map(Vec::from).map_err(|e| e.to_string());
    // The material's last patch is replaced, so its files are free again.
    let own = e.mat_edits.get(path).map(|x| x.textures.clone()).unwrap_or_default();
    let free = |p: &str| !v.layers().contains(p) && (own.contains(p) || !v.is_edited(p));
    dl_preview::patch_material_alpha(&m, path, &read, input, outline, &|t| material_users(v, t), &free).map_err(|e| e.to_string())
}

/// The image file given to the material at `path`: to its colour texture as it is now, or as it was before a patch.
fn material_picture(v: &View, e: &Edits, path: &str) -> Option<Blob> {
    let given = |m: Blob| material_color_texture(&m).and_then(|t| e.tex_edits.get(&t)).and_then(|x| x.picture.clone());
    v.upto(Kind::Texture, path).ok().and_then(given).or_else(|| v.below(Kind::Texture, path).ok().and_then(given))
}

/// Puts `mp` in the store in place of the last patch of the material at `path`, with the image file its colours came
/// from and the material's other copies of it; returns every file of the patch itself.
fn store_patch(e: &mut Edits, path: &str, mp: dl_preview::MaterialPatch, picture: Option<Blob>, copies: Vec<(String, TexEdit)>) -> Vec<String> {
    let main = mp.color_path;
    let color = TexEdit { picture, alpha: true, ..TexEdit::new(mp.color.vtex_c.into(), mp.color.transparent) };
    let mut files = vec![(main.clone(), color)];
    if let Some((p, bytes)) = mp.outline {
        files.push((p, TexEdit::new(bytes.into(), 0.0)));
    }
    if let Some((p, Some(bytes))) = mp.metalness {
        files.push((p, TexEdit::new(bytes.into(), 0.0)));
    }
    let mut written: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    if let Some(old) = e.mat_edits.get(path).map(|x| x.textures.iter().cloned().collect::<Vec<_>>()) {
        revert_textures(e, Some(&old), Some(path));
    }
    let own = files.len();
    files.extend(copies);
    if let Some(bytes) = mp.material {
        e.mat_edits.insert(path.to_owned(), MatEdit { bytes: bytes.into(), textures: files.iter().map(|(p, _)| p.clone()).collect() });
        written.push(path.to_owned());
    }
    for (i, (p, x)) in files.into_iter().enumerate() {
        if i == 0 || i >= own {
            give(e, path, &main, p, x);
        } else {
            e.tex_edits.insert(p, x);
        }
    }
    written
}

/// Give a texture (or a material's color texture) the alpha of a PNG, keeping the texture's own
/// colors. On a material its alpha plan is applied too, so the alpha shows in game. The rebuilt
/// files are kept until packed, like the other edits, and show right away in the previews and
/// the model viewer.
#[tauri::command(async)]
fn texture_alpha<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
    png_path: String,
    outline: Option<bool>,
    state: State<AppState>,
) -> Result<TexAlpha, String> {
    let of = state.mod_no();
    let e = state.edits();
    let v = view_of(open_archive(&state)?, &e);
    let png = std::fs::read(&png_path).map_err(|e| format!("{png_path}: {e}"))?;
    if !path.ends_with(".vmat_c") {
        if let Some((m, _)) = e.mat_edits.iter().find(|(_, m)| m.textures.contains(&path)).filter(|_| !v.layers().contains(&path)) {
            return Err(format!("This texture was made for {m}. Open that material and add the transparency there."));
        }
        if let Some(refusal) = if dl_preview::picture_has_alpha(&png) { opaque_users_refusal(&v, &path, None) } else { None } {
            return Err(refusal);
        }
        // Always start from the original and the picture put on it, so doing it again replaces the last patch.
        let orig = v.below(Kind::Texture, &path).map_err(|e| format!("{path}: {e}"))?;
        let (picture, given) = e.tex_edits.get(&path).map(|x| (x.picture.clone(), x.given.clone())).unwrap_or_default();
        let p = dl_preview::patch_alpha(&orig, &png, picture.as_deref(), None).map_err(|e| e.to_string())?;
        let edit = TexEdit { picture, given, alpha: true, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
        put(&state, of, |e| e.tex_edits.insert(path.clone(), edit))?;
        held(&state.preview_cache).clear();
        let _ = app.emit_to("viewer", "textures-changed", ()); // the viewer may not be open
        let written = vec![path.clone()];
        return Ok(TexAlpha {
            texture: path,
            outline: None,
            width: p.width,
            height: p.height,
            png_width: p.png_width,
            png_height: p.png_height,
            transparent: p.transparent,
            written,
        });
    }
    let picture = material_picture(&v, &e, &path);
    let mp = material_patch(&v, &e, &path, dl_preview::ColorInput::Alpha { png: &png, picture: picture.as_deref() }, outline.unwrap_or(true))?;
    let p = &mp.color;
    let (texture, outline) = (mp.color_path.clone(), mp.outline.as_ref().map(|(p, _)| p.clone()));
    let (width, height, png_width, png_height, transparent) = (p.width, p.height, p.png_width, p.png_height, p.transparent);
    // Copies of the picture that an earlier patch took along stay with the new one.
    let own = e.mat_edits.get(&path).map(|x| x.textures.clone()).unwrap_or_default();
    let copies = v.below(Kind::Texture, &path).map(|m| material_picture_textures(&m)).unwrap_or_default().into_iter().skip(1);
    let copies = copies.filter(|t| own.contains(t)).filter_map(|t| e.tex_edits.get(&t).map(|x| (t.clone(), x.clone()))).collect();
    let written = put(&state, of, |e| store_patch(e, &path, mp, picture, copies))?;
    state.preview_cache.lock().unwrap().clear();
    let _ = app.emit_to("viewer", "textures-changed", ()); // the viewer may not be open
    Ok(TexAlpha { texture, outline, width, height, png_width, png_height, transparent, written })
}

#[derive(Serialize)]
struct TexImage {
    texture: String,
    /// Other copies of the picture in the material that changed too.
    also: Vec<String>,
    /// Copies that keep the old picture, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skipped: Vec<String>,
    width: u32,
    height: u32,
    png_width: u32,
    png_height: u32,
    png_alpha: bool,
    transparent: f32,
    /// The material made to show the picture's transparency, when it was opaque.
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<String>,
    /// Every file the alpha patch wrote, the material last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    written: Vec<String>,
}

/// Replace a texture's picture (or a material's color texture) with a PNG/JPG. Builds on the
/// current edit, so an alpha patched in earlier stays when the new image is opaque, unless
/// `keep_shape` is false.
#[tauri::command(async)]
fn texture_image<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
    png_path: String,
    keep_shape: Option<bool>,
    state: State<AppState>,
) -> Result<TexImage, String> {
    let of = state.mod_no();
    let e = state.edits();
    let v = view_of(open_archive(&state)?, &e);
    let png = std::fs::read(&png_path).map_err(|e| format!("{png_path}: {e}"))?;
    let see_through = dl_preview::picture_has_alpha(&png);
    let (texture, extra, filters) = if path.ends_with(".vmat_c") {
        // The material as an alpha patch left it: its colour texture may have moved.
        let m = v.upto(Kind::Texture, &path).map_err(|e| e.to_string())?;
        let mut all = material_picture_textures(&m);
        if all.is_empty() {
            return Err(format!("{path}: no color texture in this material"));
        }
        let main = all.remove(0);
        let before = v.below(Kind::Texture, &path).map_err(|e| e.to_string())?;
        // On an opaque material the transparency shows only once the material tests alpha; a patched one is patched again.
        if see_through && (dl_preview::opaque_color(&m, &main) || e.mat_edits.contains_key(&path)) {
            // The outline stays out of it when the creator left it out.
            let mask = dl_preview::outline_texture(&m);
            let outline = e.mat_edits.get(&path).is_none_or(|x| mask.is_none_or(|t| x.textures.contains(&t)));
            let mp = material_patch(&v, &e, &path, dl_preview::ColorInput::Picture(&png), outline)?;
            let copies = material_picture_textures(&before).into_iter().skip(1).filter(|t| *t != mp.color_path).collect::<Vec<_>>();
            let c = &mp.color;
            let (texture, width, height, png_width, png_height, transparent) =
                (mp.color_path.clone(), c.width, c.height, c.png_width, c.png_height, c.transparent);
            let (copies, skipped) = image_copies(&v, &path, &copies, &png);
            let also = copies.iter().map(|(p, _)| p.clone()).collect();
            let written = put(&state, of, |e| store_patch(e, &path, mp, Some(png.into()), copies))?;
            let material = written.contains(&path).then_some(path);
            held(&state.preview_cache).clear();
            let _ = app.emit_to("viewer", "textures-changed", ());
            return Ok(TexImage { texture, also, skipped, width, height, png_width, png_height, png_alpha: true, transparent, material, written });
        }
        if let Some(refusal) = if see_through { opaque_users_refusal(&v, &main, Some(&path)) } else { None } {
            return Err(refusal);
        }
        let filters = dl_preview::color_mip_filters(&m, &main);
        (main, all, filters)
    } else {
        if let Some(refusal) = if see_through { opaque_users_refusal(&v, &path, None) } else { None } {
            return Err(refusal);
        }
        (path.clone(), vec![], None)
    };
    let cur = v.upto(Kind::Texture, &texture).map_err(|e| format!("{texture}: {e}"))?;
    let p = dl_preview::replace_image_filtered(&cur, &png, keep_shape.unwrap_or(true), filters).map_err(|e| e.to_string())?;
    let (copies, skipped) = image_copies(&v, &path, &extra, &png);
    let also: Vec<String> = copies.iter().map(|(p, _)| p.clone()).collect();
    // The transparency put in before stays under an opaque picture.
    let alpha = !p.png_alpha && keep_shape.unwrap_or(true) && e.tex_edits.get(&texture).is_some_and(|x| x.alpha);
    let edit = TexEdit { picture: Some(png.into()), alpha, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
    put(&state, of, |e| {
        if path == texture {
            e.tex_edits.insert(texture.clone(), edit);
        } else {
            give(e, &path, &texture, texture.clone(), edit);
        }
        if let Some(m) = e.mat_edits.get(&path).cloned() {
            let textures = m.textures.into_iter().chain(also.iter().cloned()).collect();
            e.mat_edits.insert(path.clone(), MatEdit { bytes: m.bytes, textures });
        }
        for (p, x) in copies {
            give(e, &path, &texture, p, x);
        }
    })?;
    state.preview_cache.lock().unwrap().clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(TexImage {
        texture,
        also,
        skipped,
        width: p.width,
        height: p.height,
        png_width: p.png_width,
        png_height: p.png_height,
        png_alpha: p.png_alpha,
        transparent: p.transparent,
        material: None,
        written: vec![],
    })
}

/// The shader's other copies of the picture in the material at `path`, or the old one shows through in game: those
/// that take `png`, and those that do not with why.
fn image_copies(v: &View, path: &str, copies: &[String], png: &[u8]) -> (Vec<(String, TexEdit)>, Vec<String>) {
    let see_through = dl_preview::picture_has_alpha(png);
    let picture = Blob::from(png.to_vec());
    let made = |t: &String| -> Result<TexEdit, String> {
        if let Some(refusal) = if see_through { opaque_users_refusal(v, t, Some(path)) } else { None } {
            return Err(refusal);
        }
        let b = v.upto(Kind::Texture, t).map_err(|e| e.to_string())?;
        let x = dl_preview::replace_image(&b, png).map_err(|e| e.to_string())?;
        Ok(TexEdit { picture: Some(picture.clone()), ..TexEdit::new(x.vtex_c.into(), x.transparent) })
    };
    let (mut done, mut skipped) = (vec![], vec![]);
    for t in copies {
        match made(t) {
            Ok(x) => done.push((t.clone(), x)),
            Err(e) => skipped.push(format!("{t}: {e}")),
        }
    }
    (done, skipped)
}

/// What the picture and transparency of a texture or material are now.
#[derive(Debug, Default, Serialize)]
struct TexCards {
    /// The creator's image is in it, and the files to take back for it.
    picture: bool,
    picture_files: Vec<String>,
    /// A PNG's transparency is in it, with the see-through share.
    alpha: bool,
    transparent: f32,
    alpha_files: Vec<String>,
    /// The outline mask was rebuilt with it.
    outline: bool,
}

/// What the Image and Transparency cards of the file at `path` say, read from the edits themselves.
#[tauri::command(async)]
fn texture_cards(path: String, state: State<AppState>) -> Result<TexCards, String> {
    let e = state.edits();
    if !path.ends_with(".vmat_c") {
        let Some(x) = e.tex_edits.get(&path) else { return Ok(TexCards::default()) };
        let files = |on: bool| if on { vec![path.clone()] } else { Vec::new() };
        // Undone together: one file holds both.
        let (picture, alpha) = (x.picture.is_some(), x.alpha);
        return Ok(TexCards { picture, picture_files: files(picture), alpha, transparent: x.transparent, alpha_files: files(alpha), outline: false });
    }
    let v = view_of(open_archive(&state)?, &e);
    let m = v.upto(Kind::Texture, &path).map_err(|e| e.to_string())?;
    // Under a patch the picture may still be on the material's first texture.
    let mut given = material_picture_textures(&m);
    given.extend(v.below(Kind::Texture, &path).map(|m| material_picture_textures(&m)).unwrap_or_default());
    given.sort();
    given.dedup();
    given.retain(|t| e.tex_edits.get(t).is_some_and(|x| x.picture.is_some() && x.shows(t, &path)));
    let main = material_color_texture(&m).and_then(|t| e.tex_edits.get(&t).map(|x| (t, x)));
    let patch = e.mat_edits.get(&path);
    let alpha = patch.is_some() || main.as_ref().is_some_and(|(_, x)| x.alpha);
    let outline = dl_preview::outline_texture(&m).is_some_and(|t| e.tex_edits.contains_key(&t));
    let alpha_files = match patch {
        Some(p) => p.textures.iter().cloned().collect(),
        None => main.iter().filter(|_| alpha).map(|(t, _)| t.clone()).chain(dl_preview::outline_texture(&m).filter(|_| alpha && outline)).collect(),
    };
    Ok(TexCards { picture: !given.is_empty(), picture_files: given, alpha, transparent: main.map_or(0.0, |(_, x)| x.transparent), alpha_files, outline })
}

#[derive(Serialize)]
struct TexEditInfo {
    path: String,
    transparent: f32,
}

/// Textures with a patched alpha, waiting to be packed.
#[tauri::command]
fn texture_edits(state: State<AppState>) -> Vec<TexEditInfo> {
    state.edits().tex_edits.iter().map(|(p, e)| TexEditInfo { path: p.clone(), transparent: e.transparent }).collect()
}

/// The materials whose patch goes with the texture at `path`.
fn patches_with(e: &Edits, path: &str) -> Vec<String> {
    e.mat_edits.iter().filter(|(_, m)| m.textures.contains(path)).map(|(p, _)| p.clone()).collect()
}

/// The materials besides `by` whose picture stays in the texture at `path` once those at `going` are taken back.
fn also_given(e: &Edits, path: &str, by: Option<&str>, going: &std::collections::BTreeSet<String>) -> Vec<(String, String)> {
    let Some(x) = e.tex_edits.get(path) else { return Vec::new() };
    let theirs = by.is_some_and(|m| x.given.contains_key(m));
    let lives = |t: &str| if t == path { theirs } else { !going.contains(t) && e.tex_edits.get(t).is_some_and(|x| x.picture.is_some()) };
    x.given.iter().filter(|(m, t)| Some(m.as_str()) != by && lives(t)).map(|(m, t)| (m.clone(), t.clone())).collect()
}

/// Drops `paths` (`None` = every texture) with their patch: that of `by`, else the only one. Returns what others still use.
fn revert_textures(e: &mut Edits, paths: Option<&[String]>, by: Option<&str>) -> Vec<String> {
    let Some(paths) = paths else {
        e.tex_edits.clear();
        e.mat_edits.clear();
        return Vec::new();
    };
    let mut asked = std::collections::BTreeSet::new();
    for p in paths {
        let with = patches_with(e, p);
        match by {
            Some(m) => asked.extend(with.into_iter().filter(|x| x == m)),
            None if with.len() == 1 => asked.extend(with),
            None => {}
        }
    }
    let who = by.map(str::to_owned).or_else(|| asked.first().filter(|_| asked.len() == 1).cloned());
    let mut theirs = std::collections::BTreeSet::new();
    for m in asked {
        theirs.extend(e.mat_edits.remove(&m).into_iter().flat_map(|x| x.textures));
    }
    let going: std::collections::BTreeSet<String> = theirs.iter().chain(paths).cloned().collect();
    let mut kept = Vec::new();
    for p in &going {
        let left = patches_with(e, p);
        let used = !left.is_empty() || !also_given(e, p, who.as_deref(), &going).is_empty();
        if used && (by.is_some() || theirs.contains(p)) {
            if let Some(x) = who.as_ref().and_then(|m| e.tex_edits.get(p).filter(|x| x.given.contains_key(m)).cloned().map(|x| (m, x))) {
                let (m, mut x) = x;
                x.given.remove(m);
                e.tex_edits.insert(p.clone(), x);
            }
            kept.push(p.clone());
            continue;
        }
        for m in left {
            if let Some(x) = e.mat_edits.get_mut(&m) {
                x.textures.remove(p);
            }
        }
        if e.tex_edits.contains_key(p) {
            e.tex_edits.remove(p);
        }
    }
    kept
}

/// Drops patched textures (`None` = all of them); a copy another material uses stays, with that one's picture.
#[tauri::command(async)]
fn texture_revert<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    paths: Option<Vec<String>>,
    material: Option<String>,
    state: State<AppState>,
) -> Result<(), String> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    change(&state, of, |e| {
        for p in revert_textures(e, paths.as_deref(), material.as_deref()) {
            let (Some(layers), Some(old)) = (layers.clone(), e.tex_edits.get(&p).cloned()) else { continue };
            let v = view_of(layers.clone(), e);
            let given = old.given.iter().filter(|(_, t)| **t != p).map(|(m, t)| (m.clone(), e.tex_edits.get(t).and_then(|x| x.picture.clone())));
            let patched = patches_with(e, &p).into_iter().map(|m| (m.clone(), material_picture(&v, e, &m)));
            let users: Vec<(String, Blob)> = given.chain(patched).filter_map(|(m, b)| Some((m, b?))).collect();
            let own = old.given.values().any(|t| *t == p);
            if own || users.iter().any(|(_, b)| Some(b) == old.picture.as_ref()) {
                continue;
            }
            // It shows the picture that was taken back: made again from the material's own bytes.
            let Some((m, b)) = users.first() else { continue };
            e.tex_edits.remove(&p);
            let made = image_copies(&view_of(layers, e), m, std::slice::from_ref(&p), b).0.pop();
            let given = old.given.clone();
            e.tex_edits.insert(p, made.map_or(old, |(_, x)| TexEdit { given, ..x }));
        }
        Ok(())
    })?;
    held(&state.preview_cache).clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(())
}

/// A model decoded and drawn ahead of time.
struct Prepared {
    path: String,
    /// Opened when an animation is asked for, if the rest came from the disk cache.
    session: std::sync::OnceLock<Arc<ModelSession>>,
    summary: dl_preview::SessionSummary,
    glb: Vec<u8>,
}

impl Prepared {
    fn session(&self, state: &State<AppState>) -> Result<Arc<ModelSession>, String> {
        if let Some(s) = self.session.get() {
            return Ok(s.clone());
        }
        let v = view(state)?;
        let bytes = v.current(&self.path).map_err(|e| e.to_string())?;
        let clips = clips_of_model(state, v.layers(), &self.path);
        let mut s = ModelSession::open(&bytes, &self.path, &VpkResolver(v)).map_err(|e| e.to_string())?;
        s.add_clips(&clips);
        Ok(self.session.get_or_init(|| Arc::new(s)).clone())
    }
}

/// Whether an edit changed this file (or, for a folder listed as `L:dir|suffix`, one in it).
fn edited(v: &View, path: &str) -> bool {
    match path.strip_prefix("L:").and_then(|p| p.split_once('|')) {
        Some((dir, _)) => v.edited_under(dir),
        None => v.is_edited(path),
    }
}

const PREVIEW_CACHE: usize = 4;

fn cached(state: &AppState, path: &str) -> Option<Arc<Prepared>> {
    let mut c = state.preview_cache.lock().unwrap();
    let i = c.iter().position(|(p, _)| p == path)?;
    let hit = c.remove(i);
    let out = hit.1.clone();
    c.push(hit); // most recent last
    Some(out)
}

/// Decode a model and build its textured mesh, keeping the result for the viewer.
fn prepare(state: &State<AppState>, path: &str) -> Result<Arc<Prepared>, String> {
    if let Some(p) = cached(state, path) {
        return Ok(p);
    }
    let v = view(state)?;
    let kept = state.cache.model(path, v.layers(), &|p| edited(&v, p));
    let clips = clips_of_model(state, v.layers(), path);
    let p = Arc::new(if let Some((mut summary, glb)) = kept {
        summary.add_clips(path, &clips);
        Prepared { path: path.to_string(), session: Default::default(), summary, glb }
    } else {
        let bytes = v.current(path).map_err(|e| e.to_string())?;
        let src = VpkResolver(v);
        let mut session = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
        session.add_clips(&clips);
        let summary = session.summary(&src);
        let glb = session.glb(&src, 1024).map_err(|e| e.to_string())?;
        Prepared { path: path.to_string(), session: Arc::new(session).into(), summary, glb }
    });
    let mut c = state.preview_cache.lock().unwrap();
    c.retain(|(k, _)| k != path);
    c.push((path.to_string(), p.clone()));
    while c.len() > PREVIEW_CACHE {
        c.remove(0);
    }
    Ok(p)
}

/// A model's details for an inline preview (built once, shared with the viewer window).
#[tauri::command(async)]
fn model_preview(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    wait_built(&state, &path);
    Ok(prepare(&state, &path)?.summary.clone())
}

/// The textured mesh of `path` (bind pose) for an inline preview.
#[tauri::command(async)]
fn model_preview_glb(path: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    wait_built(&state, &path);
    Ok(tauri::ipc::Response::new(prepare(&state, &path)?.glb.clone()))
}

/// When the model is being built ahead of time, wait for that instead of building it twice.
fn wait_built(state: &State<AppState>, path: &str) {
    for _ in 0..600 {
        if !held(&state.preview_building).contains(path) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[derive(Serialize)]
struct KindStat {
    ext: String,
    count: usize,
    bytes: u64,
}

#[derive(Serialize)]
struct VpkOverview {
    files: usize,
    bytes: u64,
    kinds: Vec<KindStat>,
    biggest: Vec<(String, u64)>,
    folders: Vec<(String, usize, u64)>,
}

/// What the opened mod holds: file types, biggest files and top folders.
#[tauri::command(async)]
fn vpk_overview(state: State<AppState>) -> Result<VpkOverview, String> {
    let l = open_archive(&state)?;
    let mut kinds: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut folders: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut all: Vec<(String, u64)> = Vec::new();
    let (mut files, mut bytes) = (0usize, 0u64);
    for e in l.top().entries() {
        let size = e.size();
        files += 1;
        bytes += size;
        let ext = e.path().rsplit_once('.').map(|x| x.1.to_string()).unwrap_or_default();
        let k = kinds.entry(ext).or_default();
        k.0 += 1;
        k.1 += size;
        let top: Vec<&str> = e.path().splitn(3, '/').collect();
        let f = if top.len() > 2 { format!("{}/{}", top[0], top[1]) } else { top[0].to_string() };
        let fo = folders.entry(f).or_default();
        fo.0 += 1;
        fo.1 += size;
        all.push((e.path().to_owned(), size));
    }
    all.sort_by(|a, b| b.1.cmp(&a.1));
    all.truncate(8);
    let mut kinds: Vec<KindStat> = kinds.into_iter().map(|(ext, (count, bytes))| KindStat { ext, count, bytes }).collect();
    kinds.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let mut folders: Vec<(String, usize, u64)> = folders.into_iter().map(|(k, (c, b))| (k, c, b)).collect();
    folders.sort_by(|a, b| b.2.cmp(&a.2));
    folders.truncate(8);
    Ok(VpkOverview { files, bytes, kinds, biggest: all, folders })
}

/// Build a model in the background so the viewer can show it at once later. Also gets the
/// (hidden) viewer window ready, so opening it doesn't wait for a new window either.
#[tauri::command(async)]
fn model_prepare<R: tauri::Runtime>(app: tauri::AppHandle<R>, path: String, state: State<AppState>) {
    ensure_viewer_window(&app, false);
    if cached(&state, &path).is_some() {
        return;
    }
    let Some(_building) = Building::start(&state.preview_building, &path) else { return };
    let _ = prepare(&state, &path);
}

/// A model being built; no longer so when dropped, after a panic too.
struct Building<'a>(&'a Mutex<std::collections::BTreeSet<String>>, &'a str);
impl<'a> Building<'a> {
    fn start(all: &'a Mutex<std::collections::BTreeSet<String>>, path: &'a str) -> Option<Self> {
        let new = held(all).insert(path.to_string());
        new.then(|| Self(all, path))
    }
}
impl Drop for Building<'_> {
    fn drop(&mut self) {
        held(self.0).remove(self.1);
    }
}

/// Open a model for the viewer window: decode it and list its clips and materials.
#[tauri::command(async)]
fn model_open(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    wait_built(&state, &path);
    let p = prepare(&state, &path)?;
    *state.session.lock().unwrap() = Some(p.clone());
    Ok(p.summary.clone())
}

/// The open model's textured mesh in bind pose, as raw `.glb` bytes.
#[tauri::command(async)]
fn model_glb(state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let target = state.viewer_target.lock().unwrap().clone().ok_or("no model open")?;
    let p = prepare(&state, &target)?;
    Ok(tauri::ipc::Response::new(p.glb.clone()))
}

/// One clip of the open model. Reply layout: `u32 LE json_len`, clip info as JSON,
/// then a skeleton-only `.glb` holding just that animation.
#[tauri::command(async)]
fn model_clip_glb(index: usize, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let (v, session) = (view(&state)?, open_session(&state)?.session(&state)?);
    clip_reply(session.clip_glb(index, &VpkResolver(v)).map_err(|e| e.to_string())?)
}

/// The clip the hero select shows `path` in, laid out like `model_clip_glb`; empty when there is none.
/// `game`: the model as the extractor opened it, not the mod's.
#[tauri::command(async)]
fn model_opening_glb(path: String, game: bool, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let (v, session) = if game {
        let v = View::new(extra::extractor(&state)?);
        let bytes = v.current(&path).map_err(|e| e.to_string())?;
        let mut s = ModelSession::open(&bytes, &path, &VpkResolver(v.clone())).map_err(|e| e.to_string())?;
        s.add_clips(&s.opening().map(|o| o.file).into_iter().collect::<Vec<_>>());
        (v, Arc::new(s))
    } else {
        wait_built(&state, &path);
        let p = prepare(&state, &path)?;
        if p.summary.opening.as_ref().is_none_or(|o| o.index.is_none()) {
            return Ok(tauri::ipc::Response::new(Vec::new()));
        }
        (view(&state)?, p.session(&state)?)
    };
    let Some((looping, index)) = session.opening().and_then(|o| Some((o.looping, o.index?))) else {
        return Ok(tauri::ipc::Response::new(Vec::new()));
    };
    let mut clip = session.clip_glb(index, &VpkResolver(v)).map_err(|e| e.to_string())?;
    clip.info.looping = Some(looping);
    clip_reply(clip)
}

fn clip_reply(clip: dl_preview::ClipGlb) -> Result<tauri::ipc::Response, String> {
    let json = serde_json::to_vec(&clip.info).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(4 + json.len() + clip.glb.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&clip.glb);
    Ok(tauri::ipc::Response::new(out))
}

/// Show a model in the viewer window, creating the window the first time.
/// `async` because creating a window from a sync command can deadlock on Windows.
#[tauri::command(async)]
fn open_viewer_window<R: tauri::Runtime>(app: tauri::AppHandle<R>, path: String, clip: Option<String>, state: State<AppState>) -> Result<(), String> {
    let same = state.viewer_target.lock().unwrap().as_deref() == Some(path.as_str());
    *state.viewer_target.lock().unwrap() = Some(path.clone());
    let has_clip = clip.is_some();
    *state.viewer_clip.lock().unwrap() = clip;
    if let Some(w) = app.get_webview_window("viewer") {
        if same {
            // Same model already loaded: just show it (and play the clip, if one was asked).
            if has_clip {
                app.emit_to("viewer", "viewer-play", ()).map_err(|e| e.to_string())?;
            }
        } else {
            app.emit_to("viewer", "viewer-open", path).map_err(|e| e.to_string())?;
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    } else {
        ensure_viewer_window(&app, true);
    }
    Ok(())
}

/// Create the viewer window if it isn't there yet (`visible` false keeps it hidden, ready).
fn ensure_viewer_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>, visible: bool) {
    if app.get_webview_window("viewer").is_some() {
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "viewer", WebviewUrl::App("index.html".into()))
        .title("Deadforge - Model Viewer")
        .inner_size(1360.0, 860.0)
        .min_inner_size(900.0, 560.0)
        .visible(visible)
        .disable_drag_drop_handler() // same as the main window: the page handles drops
        .build();
}

/// The clip the viewer should play now (asked from the Animations page), taken once.
#[tauri::command]
fn viewer_take_clip(state: State<AppState>) -> Option<String> {
    state.viewer_clip.lock().unwrap().take()
}

/// The model the viewer window should show right now, if any.
#[tauri::command]
fn viewer_target(state: State<AppState>) -> Option<String> {
    state.viewer_target.lock().unwrap().clone()
}

fn clear_voice(state: &AppState) {
    *state.voice.lock().unwrap() = None;
    *state.voice_full.lock().unwrap() = None;
    *held(&state.voice_events_map) = None;
    *state.voice_scope.lock().unwrap() = None;
}

/// A game VPK that is the opened file itself would only duplicate it.
fn is_same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Open a VPK. If it is not the game's own, the game VPK is put under it so files
/// the mod does not carry (voicelines, particles, ...) still show up. `game_path`
/// picks that VPK; without it the app looks near the opened file and in Steam folders.
/// Refuses while changes are not saved, unless `discard`.
#[tauri::command(async)]
fn open_vpk(path: String, game_path: Option<String>, discard: Option<bool>, state: State<AppState>) -> Result<SearchResult, String> {
    open_mod(&state, path, game_path, discard == Some(true))
}

const NOT_SAVED: &str = "The opened mod has changes that are not saved. Save or discard them first.";

fn open_mod(state: &AppState, path: String, game_path: Option<String>, discard: bool) -> Result<SearchResult, String> {
    // Before a zip is unpacked for nothing; asked again under the lock below.
    if extra::is_dirty(state) && !discard {
        return Err(NOT_SAVED.into());
    }
    let path = modzip::vpk_of(&path)?;
    let top = VpkArchive::open(&path).map_err(|e| e.to_string())?;
    let opened = std::path::Path::new(&path);
    let base = match game_path.filter(|g| !is_same_file(std::path::Path::new(g), opened)) {
        Some(g) => Some(VpkArchive::open(&g).map_err(|e| format!("game VPK {g}: {e}"))?),
        None => dl_game::guess_game_vpk(opened).and_then(|g| VpkArchive::open(g).ok()),
    };
    let layers = Layers::new(top, base);
    let result = to_result(&layers, "");
    extra::save_catches_up(state, opened, layers.top());
    // One step under the store's lock, so an edit lands before it or not at all.
    let mut edits = held(&state.store);
    if extra::is_dirty(state) && !discard {
        return Err(NOT_SAVED.into());
    }
    state.mod_no.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *state.vpk.lock().unwrap() = Some(Arc::new(layers));
    clear_voice(state); // index belongs to the old archive
    *edits = Edits::default(); // edits belong to the old VPK
    state.preview_cache.lock().unwrap().clear();
    extra::clear_history(state);
    *held(&state.replaced) = None;
    Ok(result)
}

/// Attach, change or (with `None`) remove the game VPK under the open VPK.
#[tauri::command(async)]
fn set_game_vpk(path: Option<String>, state: State<AppState>) -> Result<SearchResult, String> {
    let _one = held(&state.files);
    let of = state.mod_no();
    let current = open_archive(&state)?;
    let opened = backups::opened_path(&state, &current);
    // After an install the file is the pack: the mod under it is the backup.
    let original = held(&state.replaced).as_ref().map(|r| r.original.clone());
    if original.is_some() && !backups::in_one_file(current.top()) {
        return Err("This mod comes in several files and your pack lies over it. Open it again, then change the game files.".into());
    }
    let top = VpkArchive::open(original.as_deref().unwrap_or(&opened)).map_err(|e| e.to_string())?;
    let base = match path.as_ref().filter(|g| !is_same_file(std::path::Path::new(g.as_str()), &opened)) {
        Some(g) => Some(VpkArchive::open(g).map_err(|e| format!("game VPK {g}: {e}"))?),
        None => None,
    };
    let layers = Layers::new(top, base);
    let mut result = to_result(&layers, "");
    result.layers.mod_path = opened.display().to_string();
    {
        let _edits = state.edits_of(of)?;
        *state.vpk.lock().unwrap() = Some(Arc::new(layers));
    }
    clear_voice(&state);
    archive_changed(&state);
    Ok(result)
}

#[tauri::command]
fn search_vpk(query: String, exts: Option<Vec<String>>, game: Option<bool>, state: State<AppState>) -> Result<SearchResult, String> {
    let guard = state.vpk.lock().unwrap();
    let vpk = guard.as_ref().ok_or("no VPK open")?;
    let mut r = to_result_with(vpk, &query, exts.as_deref(), game == Some(true));
    r.layers.mod_path = backups::opened_path(&state, vpk).display().to_string();
    Ok(r)
}

/// Extract the given entry paths into `out_dir`. Returns how many were written.
#[tauri::command]
fn extract_entries(paths: Vec<String>, out_dir: String, state: State<AppState>) -> Result<usize, String> {
    let guard = state.vpk.lock().unwrap();
    let vpk = guard.as_ref().ok_or("no VPK open")?;
    let mut n = 0;
    for p in &paths {
        vpk.extract(p, &out_dir).map_err(|e| format!("{p}: {e}"))?;
        n += 1;
    }
    Ok(n)
}

#[derive(Serialize)]
struct VoiceInfo {
    /// Filter choices for the lines currently in scope.
    facets: Facets,
    /// Every playable hero that has voice events, to pick more from.
    all_heroes: Vec<Facet>,
    /// The other speakers: shopkeeper, announcers, lines without a hero.
    others: Vec<Facet>,
    /// Heroes in scope; `None` = all (the opened VPK is the game itself).
    scope: Option<Vec<String>>,
    /// Heroes found from the opened VPK's own files.
    detected: Vec<String>,
}

fn voice_info(state: &State<AppState>) -> Result<VoiceInfo, String> {
    let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    let full = state.voice_full.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    let vpk = open_archive(state)?;
    let playable = playable(state, full.heroes());
    let detected = if vpk.has_base() { speakers_in(&vpk, &full, &playable) } else { Vec::new() };
    let scope = if vpk.has_base() { Some(state.voice_scope.lock().unwrap().clone().unwrap_or(detected.clone())) } else { None };
    let (all_heroes, others) = full.facets().heroes.into_iter().partition(|h| playable.contains(&h.id));
    Ok(VoiceInfo { facets: idx.facets(), all_heroes, others, scope, detected })
}

/// Those of `heroes` the hero select screen shows; all of them when it cannot be read.
fn playable(state: &State<AppState>, heroes: Vec<String>) -> Vec<String> {
    let known: std::collections::BTreeSet<String> = select::hero_codes(state);
    heroes.into_iter().filter(|h| known.is_empty() || known.contains(h)).collect()
}

/// Whose voicelines a mod has: heroes named in its paths, and other speakers it has clips of.
fn speakers_in(vpk: &Layers, full: &VoiceIndex, playable: &[String]) -> Vec<String> {
    let mut found = dl_voice::detect_heroes(vpk.top().entries().iter().map(|e| e.path()), &full.heroes());
    let more = full.other_speakers(playable, |c| vpk.top().get(c).is_some());
    found.extend(more.into_iter().filter(|s| !found.contains(s)).collect::<Vec<_>>());
    found
}

/// Build (or reuse) the voiceline index. A mod VPK shows voicelines only for the
/// heroes it is for (found from its files; changeable with `voice_set_scope`).
#[tauri::command(async)]
fn voice_open(state: State<AppState>) -> Result<VoiceInfo, String> {
    if state.voice.lock().unwrap().is_none() {
        let vpk = open_archive(&state)?;
        let full = Arc::new(VoiceIndex::build(&vpk).map_err(|e| e.to_string())?);
        let scoped = if vpk.has_base() {
            let det = speakers_in(&vpk, &full, &playable(&state, full.heroes()));
            *state.voice_scope.lock().unwrap() = None;
            Arc::new(full.only_heroes(&det))
        } else {
            full.clone()
        };
        *state.voice_full.lock().unwrap() = Some(full);
        *state.voice.lock().unwrap() = Some(scoped);
    }
    voice_info(&state)
}

/// Choose which heroes' voicelines are shown (mod VPKs only).
#[tauri::command]
fn voice_set_scope(heroes: Vec<String>, state: State<AppState>) -> Result<VoiceInfo, String> {
    let full = state.voice_full.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    *state.voice.lock().unwrap() = Some(Arc::new(full.only_heroes(&heroes)));
    *state.voice_scope.lock().unwrap() = Some(heroes);
    voice_info(&state)
}

#[derive(Serialize)]
struct VoicePage {
    matches: usize,
    rows: Vec<VoiceLine>,
}

/// One page of voice events that pass the filter.
#[tauri::command]
fn voice_search(filter: VoiceFilter, offset: usize, limit: usize, state: State<AppState>) -> Result<VoicePage, String> {
    let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    let filter = with_edit_sets(filter, &state);
    let mut matches = 0usize;
    let mut rows = Vec::new();
    for l in idx.search(&filter) {
        if matches >= offset && rows.len() < limit.min(1000) {
            rows.push(l.clone());
        }
        matches += 1;
    }
    Ok(VoicePage { matches, rows })
}

/// MP3 bytes of one clip (`.vsnd_c` path from a voice row), for an `<audio>` element.
/// Plays the user's replacement if there is one.
#[tauri::command(async)]
fn voice_audio(clip: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let bytes = view(&state)?.current(&clip).map_err(|e| format!("{clip}: {e}"))?;
    let mp3 = dl_voice::clip_mp3(&bytes).map_err(|e| format!("{clip}: {e}"))?;
    Ok(tauri::ipc::Response::new(mp3))
}

/// Which events files name each clip, built once for these archives.
fn events_map(state: &AppState, layers: &Arc<Layers>) -> Arc<EventsMap> {
    let mut g = held(&state.voice_events_map);
    if let Some((_, map)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return map.clone();
    }
    let map = Arc::new(EventsMap::build(layers));
    *g = Some((layers.clone(), map.clone()));
    map
}

type Clips = std::collections::BTreeSet<String>;

/// Rebuilds one events file from its original bytes with every voice edit in `e`, so each event's `vsnd_duration`
/// is its clips' length; a file that comes out unchanged is not kept.
fn rebuild_events(e: &mut Edits, layers: &Layers, file: &str) -> Result<(), String> {
    let original = layers.read(file).map_err(|err| format!("{file}: {err}"))?;
    let read = |p: &str| if layers.contains(p) { layers.read(p).map(Some).map_err(|err| err.to_string()) } else { Ok(None) };
    let rebuilt = dl_voice::update_durations(&original, &*e.voice_edits, &read).map_err(|err| format!("{file}: {err}"))?;
    match rebuilt {
        Some(bytes) => {
            e.voice_events.insert(file.to_string(), bytes.into());
        }
        None if e.voice_events.contains_key(file) => {
            e.voice_events.remove(file);
        }
        None => {}
    }
    Ok(())
}

/// Rebuilds the events files that name any of `clips`; refuses when one of them cannot be read or rebuilt.
fn sync_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Result<(), String> {
    if let Some(u) = map.unreadable_naming(clips).next() {
        return Err(format!("{}: {}", u.file, u.why));
    }
    map.files_naming(clips).into_iter().try_for_each(|file| rebuild_events(e, layers, file))
}

/// The same for taking edits back, which nothing may stop: a file that cannot be rebuilt goes back to the original.
/// Returns those files.
fn follow_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Vec<String> {
    let mut left: Vec<String> = map.unreadable_naming(clips).map(|u| u.file.clone()).collect();
    left.extend(map.files_naming(clips).into_iter().filter(|f| rebuild_events(e, layers, f).is_err()).map(str::to_string));
    for f in &left {
        if e.voice_events.contains_key(f) {
            e.voice_events.remove(f);
        }
    }
    left
}

/// Every events file built again from the files under it now. Returns those that could not be.
fn rebuild_all_events(e: &mut Edits, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>) -> Vec<String> {
    e.voice_events = Default::default();
    let clips: Clips = e.voice_edits.keys().cloned().collect();
    if clips.is_empty() {
        return Vec::new();
    }
    follow_voice_events(e, layers, &map(), &clips)
}

/// The files under the edits changed: what was built from the old ones is built again.
fn archive_changed(state: &AppState) {
    state.history.archive_changed.store(true, std::sync::atomic::Ordering::Relaxed);
    let Some(layers) = held(&state.vpk).clone() else { return };
    if state.edits().voice_edits.is_empty() {
        return;
    }
    let map = events_map(state, &layers);
    let mut g = held(&state.store);
    if held(&state.vpk).as_ref().is_some_and(|now| Arc::ptr_eq(now, &layers)) {
        rebuild_all_events(&mut g, &layers, || map);
    }
}

/// The edits saved in `dir`, with the events files of their clips rebuilt from the files under them now, and what
/// the creator should know: files that could not be rebuilt, clips the game no longer has.
fn load_saved(dir: &std::path::Path, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>) -> Result<(Edits, Vec<String>), String> {
    let mut e = saves::read(dir)?;
    let damaged = rebuild_all_events(&mut e, layers, map);
    let mut notes: Vec<String> = damaged.into_iter().map(|f| format!("{f} is damaged, so the lengths of your voicelines in it could not be set.")).collect();
    let there = |c: &str| layers.contains(c) || e.model_edits.values().any(|m| m.files.contains_key(c));
    notes.extend(e.voice_edits.keys().filter(|c| !there(c)).map(|c| format!("{c} is no longer in the game, so your sound for it will not play.")));
    notes.extend(ability_data::put_again(&mut e, layers));
    Ok((e, notes))
}

/// Changes the voice edits with `change` and rebuilds the event files of `clips`, in one step under the store's lock.
/// Taking edits back (`back`) always works; for a new edit nothing is kept when a rebuild fails.
fn write_voice<R>(state: &AppState, of: u64, clips: &Clips, back: bool, change: impl FnOnce(&mut Edits) -> R) -> Result<R, String> {
    loop {
        let layers = held(&state.vpk).clone().ok_or("no VPK open")?;
        let map = events_map(state, &layers);
        let mut g = state.edits_of(of)?;
        // Read again by the watcher meanwhile: build from the new files.
        if !held(&state.vpk).as_ref().is_some_and(|now| Arc::ptr_eq(now, &layers)) {
            continue;
        }
        let mut next = g.clone();
        let out = change(&mut next);
        if back {
            follow_voice_events(&mut next, &layers, &map, clips);
        } else {
            sync_voice_events(&mut next, &layers, &map, clips)?;
        }
        *g = next;
        held(&state.history.steps).edited();
        return Ok(out);
    }
}

#[derive(Serialize)]
struct ReplaceInfo {
    duration: f64,
    rate: u32,
    channels: u32,
    /// The user's MP3 was not in the game's shape and was encoded again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reencoded: bool,
}

/// Replace clips with the user's sound file (MP3, WAV, OGG, FLAC or M4A).
/// Give every take of a line to make the whole line say the new audio. Each
/// clip being replaced is the template for its new `.vsnd_c`. All or nothing.
#[tauri::command(async)]
fn voice_replace(clips: Vec<String>, audio_path: String, state: State<AppState>) -> Result<ReplaceInfo, String> {
    if clips.is_empty() {
        return Err("no clip to replace".into());
    }
    let of = state.mod_no();
    let audio = dl_voice::load_audio(std::path::Path::new(&audio_path)).map_err(|e| e.to_string())?;
    let mut minted = Vec::with_capacity(clips.len());
    let mut last = None;
    let v = view(&state)?;
    for clip in clips {
        // The clip as it stands now is the template.
        let donor = v.upto(Kind::Voice, &clip).map_err(|e| format!("{clip}: {e}"))?;
        let (compiled, info) = dl_voice::mint_clip(&donor, &audio).map_err(|e| format!("{clip}: {e}"))?;
        last = Some(info);
        minted.push((clip, compiled));
    }
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(&state, of, &changed, false, |e| {
        for (clip, compiled) in minted {
            e.voice_muted.remove(&clip);
            e.voice_edits.insert(clip, compiled.into());
        }
    })?;
    let info = last.expect("at least one clip");
    Ok(ReplaceInfo { duration: info.duration, rate: info.rate, channels: info.channels, reencoded: audio.reencoded })
}

/// Undo a replacement or a mute.
#[tauri::command(async)]
fn voice_revert(clip: String, state: State<AppState>) -> Result<(), String> {
    write_voice(&state, state.mod_no(), &[clip.clone()].into(), true, |e| {
        e.voice_edits.remove(&clip);
        e.voice_muted.remove(&clip);
    })
}

#[derive(Serialize)]
struct EditInfo {
    clip: String,
    /// `true` = silenced, `false` = the user's own audio.
    muted: bool,
}

/// Clips edited so far.
#[tauri::command]
fn voice_edits(state: State<AppState>) -> Vec<EditInfo> {
    let e = state.edits();
    e.voice_edits.keys().map(|c| EditInfo { clip: c.clone(), muted: e.voice_muted.contains(c) }).collect()
}

/// Make clips silent (`mute`), or take the silence off again. Unmuting leaves
/// clips that hold the user's own audio alone. Returns how many changed.
fn set_muted(of: u64, clips: Vec<String>, mute: bool, state: &State<AppState>) -> Result<usize, String> {
    if !mute {
        let changed = clips.iter().cloned().collect();
        return write_voice(state, of, &changed, true, |e| {
            let mut n = 0;
            for c in clips {
                if e.voice_muted.remove(&c) {
                    e.voice_edits.remove(&c);
                    n += 1;
                }
            }
            n
        });
    }
    let vpk = open_archive(state)?;
    let already = state.edits().voice_muted;
    let mut minted = Vec::new();
    for clip in clips.into_iter().filter(|c| !already.contains(c)) {
        // Template from the VPK's own clip, so muting a replaced clip works too.
        let donor = vpk.read(&clip).map_err(|e| format!("{clip}: {e}"))?;
        let silent = dl_voice::mint_silent(&donor).map_err(|e| format!("{clip}: {e}"))?;
        minted.push((clip, silent));
    }
    let n = minted.len();
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(state, of, &changed, false, |e| {
        for (clip, b) in minted {
            e.voice_muted.insert(clip.clone());
            e.voice_edits.insert(clip, b.into());
        }
    })?;
    Ok(n)
}

/// Mute or unmute the given clips (one line, or one take).
#[tauri::command(async)]
fn voice_mute_clips(clips: Vec<String>, mute: bool, state: State<AppState>) -> Result<usize, String> {
    set_muted(state.mod_no(), clips, mute, &state)
}

/// Mute or unmute every clip of every line that passes the filter (a whole tree branch).
#[tauri::command(async)]
fn voice_mute_matching(filter: VoiceFilter, mute: bool, state: State<AppState>) -> Result<usize, String> {
    let of = state.mod_no();
    let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    set_muted(of, idx.clips_matching(&with_edit_sets(filter, &state)), mute, &state)
}

/// The filter, with the edited/muted clip sets its `edited` field looks at.
fn with_edit_sets(mut f: VoiceFilter, state: &State<AppState>) -> VoiceFilter {
    if f.edited.is_some() {
        let e = state.edits();
        f.edited_clips = Arc::new(e.voice_edits.keys().cloned().collect());
        f.muted_clips = Arc::new((*e.voice_muted).clone());
    }
    f
}

/// Save the bytes of a file dropped on the page (the page cannot see its
/// path) to a temp file and return that path. Body = the file; header `x-ext`
/// = its extension. Drops older than an hour are cleaned up on the way.
#[tauri::command]
fn voice_stage_file(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let ext: String =
        request.headers().get("x-ext").and_then(|v| v.to_str().ok()).unwrap_or("bin").chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let dir = std::env::temp_dir().join("deadlock-tool-drops");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
            if old.is_some_and(|d| d.as_secs() > 3600) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("drop-{n}.{}", if ext.is_empty() { "bin" } else { &ext }));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Put every edit of the lines that pass the filter back to the original (a whole tree branch).
#[tauri::command(async)]
fn voice_revert_matching(filter: VoiceFilter, state: State<AppState>) -> Result<usize, String> {
    let of = state.mod_no();
    let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    let clips = idx.clips_matching(&with_edit_sets(filter, &state));
    let changed = clips.iter().cloned().collect();
    write_voice(&state, of, &changed, true, |e| {
        let mut n = 0;
        for c in clips {
            e.voice_muted.remove(&c);
            if e.voice_edits.remove(&c).is_some() {
                n += 1;
            }
        }
        n
    })
}

#[derive(Serialize)]
struct SpreadInfo {
    clips: usize,
    files: usize,
    /// Most times one file was used.
    max_uses: usize,
    /// How many of the user's MP3s were not in the game's shape and were encoded again.
    #[serde(skip_serializing_if = "is_zero")]
    reencoded: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Replace many clips from several sound files at once: the files are dealt out
/// in shuffled order so each is used about equally and a line's takes differ.
/// `clips` = the takes of one line; else every line that passes `filter`.
#[tauri::command(async)]
fn voice_replace_spread(
    clips: Option<Vec<String>>,
    filter: Option<VoiceFilter>,
    audio_paths: Vec<String>,
    state: State<AppState>,
) -> Result<SpreadInfo, String> {
    if audio_paths.is_empty() {
        return Err("no sound files".into());
    }
    let of = state.mod_no();
    let lines: Vec<Vec<String>> = match (clips, filter) {
        (Some(c), _) => vec![c],
        (None, Some(f)) => {
            let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
            let f = with_edit_sets(f, &state);
            idx.lines_matching(&f).into_iter().map(|l| l.clips.clone()).collect()
        }
        (None, None) => return Err("nothing to replace".into()),
    };
    let mut mp3s = Vec::with_capacity(audio_paths.len());
    for p in &audio_paths {
        let m = dl_voice::load_audio(std::path::Path::new(p)).map_err(|e| format!("{p}: {e}"))?;
        mp3s.push(m);
    }
    let seed = spread_seed();
    let plan = dl_voice::spread_files(&lines, mp3s.len(), seed);
    if plan.is_empty() {
        return Err("those lines have no clips".into());
    }
    let vpk = open_archive(&state)?;
    let mut minted = Vec::with_capacity(plan.len());
    let mut uses = vec![0usize; mp3s.len()];
    for (clip, f) in plan {
        // the VPK's own clip is the template, so a branch can be re-dealt any number of times
        let donor = vpk.read(&clip).map_err(|e| format!("{clip}: {e}"))?;
        let (b, _) = dl_voice::mint_clip(&donor, &mp3s[f]).map_err(|e| format!("{clip}: {e}"))?;
        uses[f] += 1;
        minted.push((clip, b));
    }
    let n = minted.len();
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(&state, of, &changed, false, |e| {
        for (clip, b) in minted {
            e.voice_muted.remove(&clip);
            e.voice_edits.insert(clip, b.into());
        }
    })?;
    let reencoded = mp3s.iter().filter(|m| m.reencoded).count();
    Ok(SpreadInfo { clips: n, files: mp3s.len(), max_uses: uses.into_iter().max().unwrap_or(0), reencoded })
}

/// Values the command recorder fixes; never set outside its tests.
#[cfg(test)]
mod seams {
    pub static SPREAD_SEED: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);
    pub static ADDONS: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    /// Held by tests that set `ADDONS` and by tests that need the real rule.
    pub static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    /// The sandbox `%APPDATA%` lies in, while one is there.
    pub static HOME: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    /// The time an install is recorded with, in ms since 1970.
    pub static NOW: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

    /// Run once right before a pack or a backup goes over the file at its place.
    pub static BEFORE_RENAME: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> = std::sync::Mutex::new(None);

    pub fn before_rename() {
        let f = super::held(&BEFORE_RENAME).take();
        if let Some(f) = f {
            f();
        }
    }

    /// Run before each file of a mod is moved and after the last one, and before each look for a file that came late.
    pub static STEP: std::sync::Mutex<Option<Box<dyn FnMut() + Send>>> = std::sync::Mutex::new(None);

    pub fn step() {
        if let Some(f) = super::held(&STEP).as_mut() {
            f();
        }
    }

    /// No test reads or writes the creator's own files.
    pub fn in_a_sandbox(dir: &std::path::Path) {
        let ok = super::held(&HOME).as_ref().is_some_and(|h| dir.starts_with(h));
        assert!(ok, "a test would use {}: run it in a Sandbox, or put a test-saves folder beside its mod", dir.display());
    }

    /// No test writes to the addons folder (`dir`) of an installed game.
    pub fn not_the_games(dir: &std::path::Path) {
        let game = dir.parent().and_then(std::path::Path::parent).map(|g| g.join("bin").join("win64").join(&dl_data::newest().paths.install.exe));
        assert!(!game.is_some_and(|exe| exe.exists()), "a test would write to the game's own {}", dir.display());
    }
}

/// The app's own folder in `%APPDATA%` or `%LOCALAPPDATA%`.
fn app_folder(var: &str) -> std::path::PathBuf {
    let dir = std::env::var_os(var).map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Deadforge");
    #[cfg(test)]
    seams::in_a_sandbox(&dir);
    dir
}

/// The shuffle seed of `voice_replace_spread`: the clock.
fn spread_seed() -> u64 {
    #[cfg(test)]
    if let Some(s) = seams::SPREAD_SEED.lock().ok().and_then(|g| *g) {
        return s;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

/// The lines that pass the filter, as groups (power1, power2, ..., kill, ...) and topics.
#[tauri::command]
fn voice_tree(filter: VoiceFilter, state: State<AppState>) -> Result<Vec<dl_voice::TreeGroup>, String> {
    let idx = state.voice.lock().unwrap().clone().ok_or("voicelines not loaded")?;
    Ok(idx.tree(&with_edit_sets(filter, &state)))
}

/// Save a clip's audio (the replacement if there is one) as an `.mp3` file.
#[tauri::command(async)]
fn voice_save_clip(clip: String, out_path: String, state: State<AppState>) -> Result<(), String> {
    let bytes = view(&state)?.current(&clip).map_err(|e| format!("{clip}: {e}"))?;
    let mp3 = dl_voice::clip_mp3(&bytes).map_err(|e| format!("{clip}: {e}"))?;
    std::fs::write(&out_path, mp3).map_err(|e| format!("{out_path}: {e}"))
}

#[derive(Serialize)]
struct PackResult {
    path: String,
    files: usize,
    edited: usize,
    bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    other_data: bool,
}

/// The edits as the archive writer takes them: the bytes are copied here.
fn packed(edits: std::collections::BTreeMap<String, Blob>) -> std::collections::BTreeMap<String, Vec<u8>> {
    edits.into_iter().map(|(p, b)| (p, Vec::from(b))).collect()
}

#[cfg(test)]
thread_local! {
    /// Makes the read-back check of `write_pack` fail on this thread.
    static FAIL_READBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Write `out` from the opened VPK's files plus the edits (edits win), or just the edits,
/// then read it back: a pack that does not open or fails its checksums is worse than none.
/// The file is written next to `out` first and moved into place at the end.
/// `omit` leaves out effects, or with `true` the mod's own UI images and voice (not the edits).
fn write_pack(
    out: &std::path::Path,
    layers: &Layers,
    edits: std::collections::BTreeMap<String, Vec<u8>>,
    only_edits: bool,
    omit: impl Into<Omit>,
) -> Result<(usize, usize, u64), String> {
    write_pack_noted(out, layers, edits, only_edits, omit, |_| (), |tmp| std::fs::rename(tmp, out).map_err(|e| format!("{}: {e}", out.display())))
}

/// `write_pack` that shows the checked pack to `note`, and moves it into place with `place`.
fn write_pack_noted(
    out: &std::path::Path,
    layers: &Layers,
    edits: std::collections::BTreeMap<String, Vec<u8>>,
    only_edits: bool,
    omit: impl Into<Omit>,
    note: impl FnOnce(&VpkArchive),
    place: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<(usize, usize, u64), String> {
    let omit = omit.into();
    // Edits are compared with the game's lowercase paths; spellings that differ by case merge here.
    let edits: std::collections::BTreeMap<String, Vec<u8>> = edits.into_iter().map(|(p, b)| (packing::game_path(&p), b)).collect();
    let (mut files, edited) = layers
        .mod_files_with(edits, only_edits, |game, entry, data, edited| stock::skip(game, entry, data, omit.media && !edited))
        .map_err(|e| e.to_string())?;
    files.retain(|(p, _)| omit.effects.is_empty() || !omit.effects.contains(&packing::game_path(p)));
    if files.is_empty() {
        return Err("Nothing to pack. No new files or changes from the game defaults.".into());
    }
    for (p, _) in files.iter_mut() {
        *p = packing::game_path(p);
    }
    // Physics written by an older version the game can't load: repaired on the way out.
    for (p, b) in files.iter_mut().filter(|(p, _)| p.ends_with(".vmdl_c")) {
        if let Some(h) = phys_add::heal(b).map_err(|e| format!("Deadforge could not read the physics of {p}, so nothing was packed: {e}."))? {
            *b = h;
        }
    }
    panorama::fill_resized(layers, &mut files)?;
    // Paths that differ only by case are one file; the last copy wins.
    let count = files.iter().map(|(p, _)| p.as_str()).collect::<std::collections::HashSet<_>>().len();
    let name = out.file_name().and_then(|n| n.to_str()).ok_or("bad file name")?;
    let tmp = out.with_file_name(format!("{}.writing_dir.vpk", name.trim_end_matches("_dir.vpk")));
    write_vpk(&tmp, &files).map_err(|e| e.to_string())?;
    // Every failure from here on leaves neither the temporary file nor a changed target.
    let checked = (|| {
        let check = VpkArchive::open(&tmp).map_err(|e| format!("packed file does not open: {e}"))?;
        #[cfg(test)]
        if FAIL_READBACK.with(std::cell::Cell::get) {
            return Err("forced read-back failure".to_string());
        }
        for e in check.entries() {
            check.read_verified(e).map_err(|err| format!("packed file failed its check: {err}"))?;
        }
        note(&check);
        drop(check);
        #[cfg(test)]
        seams::before_rename();
        place(&tmp)
    })();
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let bytes = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    Ok((count, edited, bytes))
}

/// Whether a pack holds just the edits: when asked for, and always over the game's own archive.
fn packs_only_edits(layers: &Layers, edits: &dl_workspace::Files, asked: bool) -> Result<bool, String> {
    let only = asked || layers.opened_game();
    if only && edits.is_empty() {
        return Err("No edits to pack yet.".into());
    }
    Ok(only)
}

/// Write a VPK with the opened VPK's files plus the edits (voice and recolors; edits win), or
/// with just the edits. The result is one `*_dir.vpk` to copy into the game's addons folder.
#[tauri::command(async)]
fn pack_vpk(
    output: String,
    only_edits: bool,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
    state: State<AppState>,
) -> Result<PackResult, String> {
    let layers = open_archive(&state)?;
    let store = state.edits();
    let (edits, left_out) = effect_copy::without_left_over(&layers, &store);
    let only_edits = packs_only_edits(&layers, &edits, only_edits)?;
    let out = std::path::Path::new(&output);
    if !output.to_lowercase().ends_with("_dir.vpk") {
        return Err("the file name must end with _dir.vpk (for example pak99_dir.vpk)".into());
    }
    if is_same_file(out, &backups::opened_path(&state, &layers)) || layers.base().is_some_and(|b| is_same_file(out, b.dir_path())) {
        return Err("Choose a different output file to avoid overwriting the mod or game archive.".into());
    }
    let omit = effect_names::omitted(&layers, &store, only_edits, omit_bundled_media.unwrap_or(false), leave_unplayed.unwrap_or(false))?;
    let (unplayed, other_data) = (omit.effects.len(), omit.other_data);
    let (files, edited, bytes) = write_pack(out, &layers, packed(edits), only_edits, omit)?;
    Ok(PackResult { path: output, files, edited, bytes, left_out, unplayed, other_data })
}

/// A zip holding `files` (name, bytes) without compression (VPK data barely compresses).
fn write_stored_zip(out: &std::path::Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let mut z: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    // DOS date/time: 2026-01-01 00:00.
    let (time, date) = (0u16, ((2026 - 1980) << 9 | 1 << 5 | 1) as u16);
    for (name, data) in files {
        if z.len() as u64 + data.len() as u64 > u32::MAX as u64 {
            return Err("the mod is too big for a zip (over 4 GB)".into());
        }
        let crc = crc32fast::hash(data);
        let off = z.len() as u32;
        let n = name.as_bytes();
        z.extend_from_slice(&0x04034b50u32.to_le_bytes());
        z.extend_from_slice(&20u16.to_le_bytes()); // version needed
        z.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        z.extend_from_slice(&0u16.to_le_bytes()); // stored
        z.extend_from_slice(&time.to_le_bytes());
        z.extend_from_slice(&date.to_le_bytes());
        z.extend_from_slice(&crc.to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(n.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(n);
        z.extend_from_slice(data);
        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&time.to_le_bytes());
        central.extend_from_slice(&date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 8]); // extra, comment, disk, int attr
        central.extend_from_slice(&0u32.to_le_bytes()); // ext attr
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_off = z.len() as u32;
    z.extend_from_slice(&central);
    z.extend_from_slice(&0x06054b50u32.to_le_bytes());
    z.extend_from_slice(&[0u8; 4]);
    z.extend_from_slice(&(files.len() as u16).to_le_bytes());
    z.extend_from_slice(&(files.len() as u16).to_le_bytes());
    z.extend_from_slice(&(central.len() as u32).to_le_bytes());
    z.extend_from_slice(&cd_off.to_le_bytes());
    z.extend_from_slice(&0u16.to_le_bytes());
    // An older zip of that name stays whole until the new one is.
    let tmp = out.with_file_name(format!("{}.writing", out.file_name().unwrap_or_default().to_string_lossy()));
    let r = std::fs::write(&tmp, z).and_then(|()| std::fs::rename(&tmp, out));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(|e| format!("{}: {e}", out.display()))
}

#[derive(Serialize)]
struct DmmExport {
    path: String,
    files: usize,
    edited: usize,
    bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    other_data: bool,
}

/// The addon name inside a mod zip: one the game mounts, `pak01_dir.vpk` when none is given.
fn dmm_pak_name(name: Option<String>) -> Result<String, String> {
    match name {
        None => Ok("pak01_dir.vpk".into()),
        Some(p) if is_pak_name(&p) => Ok(p),
        Some(p) => Err(format!("{p}: the game only mounts pak01_dir.vpk to pak99_dir.vpk")),
    }
}

/// Export the mod (opened VPK + every edit) as a .zip with one `pakNN_dir.vpk` inside, ready to share.
#[tauri::command(async)]
fn export_dmm(
    output: String,
    pak_name: Option<String>,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
    state: State<AppState>,
) -> Result<DmmExport, String> {
    let layers = open_archive(&state)?;
    if extra::is_dirty(&state) {
        return Err("Save your changes first (the Save button at the top, or Ctrl+S).".into());
    }
    let store = state.edits();
    let (edits, left_out) = effect_copy::without_left_over(&layers, &store);
    let only_edits = packs_only_edits(&layers, &edits, false)?;
    let pak = dmm_pak_name(pak_name)?;
    let omit = effect_names::omitted(&layers, &store, only_edits, omit_bundled_media.unwrap_or(false), leave_unplayed.unwrap_or(false))?;
    let (unplayed, other_data) = (omit.effects.len(), omit.other_data);
    let tmp_dir = std::env::temp_dir().join(format!("deadforge_dmm_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let tmp = tmp_dir.join(&pak);
    let res = write_pack(&tmp, &layers, packed(edits), only_edits, omit);
    let out = res.and_then(|(files, edited, _)| {
        let data = std::fs::read(&tmp).map_err(|e| e.to_string())?;
        let out = std::path::Path::new(&output);
        write_stored_zip(out, &[(pak.clone(), data)])?;
        let bytes = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
        Ok(DmmExport { path: output.clone(), files, edited, bytes, left_out, unplayed, other_data })
    });
    let _ = std::fs::remove_dir_all(&tmp_dir);
    out
}

fn before_look(state: &AppState, path: &str) -> Result<Vec<u8>, String> {
    let (_, layers, edits) = state.now()?;
    particle_edit::before_look(&view_of(layers, &edits), path, &edits)
}

/// Colors inside one `.vpcf_c`, before any recolor. Read only.
#[tauri::command(async)]
fn vfx_scan(path: String, state: State<AppState>) -> Result<Vec<dl_vfx::Slot>, String> {
    let bytes = before_look(&state, &path)?;
    dl_vfx::scan_vpcf(&bytes).map_err(|e| format!("{path}: cannot read particle data: {e}"))
}

/// The decoded particle data as JSON text, to see what a file really holds.
#[tauri::command(async)]
fn vfx_raw(path: String, state: State<AppState>) -> Result<String, String> {
    let bytes = before_look(&state, &path)?;
    dl_vfx::raw_json(&bytes, 60_000).map_err(|e| format!("{path}: {e}"))
}

#[derive(Serialize)]
struct VfxFile {
    path: String,
    size: u64,
    /// `mod` (in the opened VPK) or `game` (only the game VPK has it).
    origin: String,
    /// Hero this particle belongs to, judged from its folder or file name.
    hero: Option<String>,
    /// Colors found. Only counted for the opened VPK's own files; `None` for game files.
    colors: Option<usize>,
    error: Option<String>,
    /// Neither the game nor the mod has it: a copy, or one whose file is gone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    only_edit: bool,
}

#[derive(Serialize)]
struct VfxList {
    /// Heroes whose game particles are added (the chosen ones, else the detected ones).
    heroes: Vec<String>,
    /// Heroes the opened VPK is for, judged from its own file paths.
    detected: Vec<String>,
    /// Every known hero, to pick more from.
    all_heroes: Vec<String>,
    files: Vec<VfxFile>,
    /// The opened VPK is the game itself: nothing in it is the creator's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    whole_game: bool,
}

/// Among the chosen heroes: every effect of the game.
const EVERY_EFFECT: &str = "*";

/// Hero names, taken from the game's voice events. Built once and kept.
fn known_heroes(state: &State<AppState>, layers: &Arc<Layers>) -> Vec<String> {
    if let Some(full) = state.voice_full.lock().unwrap().clone() {
        return full.heroes();
    }
    match VoiceIndex::build(layers) {
        Ok(full) => {
            let full = Arc::new(full);
            let heroes = full.heroes();
            *state.voice_full.lock().unwrap() = Some(full);
            heroes
        }
        Err(_) => Vec::new(),
    }
}

/// A folder named after the hero, or a file name that starts with `<hero>_`.
fn hero_of(path: &str, heroes: &[String]) -> Option<String> {
    let lower = path.to_lowercase();
    let mut parts: Vec<&str> = lower.split('/').collect();
    let file = parts.pop().unwrap_or("");
    heroes.iter().find(|h| parts.iter().any(|s| s == h) || file.starts_with(&format!("{h}_"))).cloned()
}

/// Particle files for the VFX tab: the opened (custom) VPK's own and copies made in the effect editor, each already scanned for
/// colors, so the tab fills itself. `include_game` adds the game's particles of the mod's
/// hero(es) (or of `heroes`, when the user picked them). Over the game's own archive no hero is
/// detected and no file is read: only names are listed.
#[tauri::command(async)]
fn vfx_list(include_game: bool, heroes: Option<Vec<String>>, state: State<AppState>) -> Result<VfxList, String> {
    let layers = open_archive(&state)?;
    let known = known_heroes(&state, &layers);
    let direct = layers.opened_game();
    // A mod holding nearly as much as the game is a copy of its pak: only what differs in it is the creator's.
    let copy_of = layers.base().filter(|b| !direct && layers.top().entries().len() * 10 >= b.entries().len() * 9);
    let as_game = |e: &VpkEntry<'_>| direct || copy_of.is_some_and(|b| b.get(e.path()).is_some_and(|g| (g.size(), g.crc()) == (e.size(), e.crc())));
    let whole_game = direct || copy_of.is_some();
    let detected = dl_voice::detect_heroes(layers.top().entries().iter().filter(|e| !as_game(e)).map(|e| e.path()), &known);
    let every = whole_game && heroes.as_ref().is_some_and(|h| h.iter().any(|x| x == EVERY_EFFECT));
    let heroes: Vec<String> = match heroes {
        Some(h) => h.into_iter().filter(|x| known.contains(x) || (every && x == EVERY_EFFECT)).collect(),
        None => detected.clone(),
    };
    let mut files: Vec<VfxFile> = layers
        .search(".vpcf_c")
        .filter(|(_, e)| e.path().ends_with(".vpcf_c"))
        .filter_map(|(origin, e)| {
            let mine = matches!(origin, Origin::Mod) && !as_game(&e);
            let hero = hero_of(e.path(), &heroes);
            let asked = (include_game || whole_game) && hero.is_some();
            if !mine && !asked && !every {
                return None;
            }
            let (colors, error) = if mine {
                match layers.read(e.path()) {
                    Ok(bytes) => match dl_vfx::scan_vpcf(&bytes) {
                        Ok(slots) => (Some(slots.len()), None),
                        Err(err) => (None, Some(err)),
                    },
                    Err(err) => (None, Some(err.to_string())),
                }
            } else {
                (None, None)
            };
            let origin = if mine { Origin::Mod } else { Origin::Game };
            Some(VfxFile { path: e.path().to_owned(), size: e.size(), origin: origin.as_str().to_string(), hero, colors, error, only_edit: false })
        })
        .collect();
    let (_, layers, edits) = state.now()?;
    let v = view_of(layers.clone(), &edits);
    files.extend(edits.vfx_edits.keys().filter(|p| !layers.contains(p)).map(|p| {
        let read = particle_edit::before_look(&v, p, &edits);
        let size = read.as_ref().map_or(0, |b| b.len() as u64);
        let (colors, error) = match read.and_then(|b| dl_vfx::scan_vpcf(&b)) {
            Ok(slots) => (Some(slots.len()), None),
            Err(e) => (None, Some(e)),
        };
        // The folder of a copy has the name of the effect that starts it.
        let named = if p.starts_with(effect_edit::OWN) { p.rsplit_once('/').map_or(p.as_str(), |(dir, _)| dir) } else { p };
        let hero = hero_of(named, &heroes);
        VfxFile { path: p.clone(), size, origin: Origin::Mod.as_str().into(), hero, colors, error, only_edit: true }
    }));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(VfxList { heroes, detected, all_heroes: playable(&state, known), files, whole_game })
}

/// The whole decoded particle file as JSON text, for the live preview: without its recolor, or with every edit.
#[tauri::command(async)]
fn vfx_data(path: String, edited: Option<bool>, state: State<AppState>) -> Result<String, String> {
    let bytes =
        if edited == Some(true) { view(&state)?.current(&path).map(Into::into).map_err(|e| format!("{path}: {e}"))? } else { before_look(&state, &path)? };
    dl_vfx::preview_json(&bytes).map_err(|e| format!("{path}: {e}"))
}

#[derive(Serialize)]
struct VfxApplied {
    path: String,
    changed: usize,
    skipped: usize,
    error: Option<String>,
    hidden: bool,
    /// Made by the recolor page, not only by the effect editor.
    look: bool,
    /// Another number with every change of the effect editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    own: Option<u32>,
}

impl VfxApplied {
    /// Nothing is different.
    fn none(path: &str) -> Self {
        Self { path: path.to_owned(), changed: 0, skipped: 0, error: None, hidden: false, look: false, own: None }
    }
}

/// Recolor these particle files (applying again replaces the last recolor) and keep the new files
/// until packed. A file whose colors do not change is left out.
#[tauri::command(async)]
fn vfx_apply(paths: Vec<String>, recolor: Recolor, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::set_look(&state, paths, |l| (l.recolor, l.heat) = (Some(recolor.clone()), None))
}

/// Give these particle files a color that changes over each particle's life ("temperature":
/// white-hot, yellow, orange, red...). Builds on a recolor already saved for the file.
#[tauri::command(async)]
fn vfx_heat(paths: Vec<String>, stops: Vec<dl_vfx::heat::Stop>, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::set_look(&state, paths, |l| l.heat = Some(stops.clone()))
}

/// Recolors waiting to be packed.
#[tauri::command]
fn vfx_edits(state: State<AppState>) -> Vec<VfxApplied> {
    state.edits().vfx_edits.iter().map(|(p, e)| e.applied(p)).collect()
}

/// Switch these particle files off: they still load, but draw nothing in game. Kept until
/// packed like a recolor (and undone the same way, with `vfx_revert`).
#[tauri::command(async)]
fn vfx_hide(paths: Vec<String>, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::hide(&state, paths)
}

/// Drop saved recolors and show hidden effects again (`None` = all of them). What the effect editor changed stays.
#[tauri::command]
fn vfx_revert(paths: Option<Vec<String>>, state: State<AppState>) -> Result<(), String> {
    put(&state, state.mod_no(), |e| {
        let paths = paths.unwrap_or_else(|| e.vfx_edits.keys().cloned().collect());
        for p in paths {
            if let Some(own) = e.vfx_edits.remove(&p).and_then(|x| x.own) {
                e.vfx_edits.insert(p, own.alone());
            }
        }
    })
}

// ---------------------------------------------------------------------------------------
// Animations: which clip each animation graph slot plays, per hero.

#[derive(Serialize)]
struct AnimHero {
    variation: String,
    skeleton: String,
    /// The model the hero's graph moves, when it exists.
    model: Option<String>,
    /// The opened mod changes this hero's model.
    in_mod: bool,
    /// The camera repair of that model, when it had something to do or say.
    #[serde(skip_serializing_if = "Option::is_none")]
    cameras: Option<CameraReport>,
    /// Physics changes that the camera repair took along, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    physics_dropped: Vec<String>,
}

/// Camera points put back as the game has them, and those that could not be, with why.
#[derive(Debug, Default, PartialEq, Serialize)]
struct CameraReport {
    changed: Vec<String>,
    skipped: Vec<String>,
    /// What could not be checked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unread: Vec<String>,
    error: Option<String>,
}

/// Physics on `models` tuned again with its own settings after an edit below it changed (the
/// camera repair added or reverted); dropped when it no longer applies.
fn retune_physics(state: &AppState, of: u64, models: &[String]) -> Vec<String> {
    let e = state.edits();
    let v = match view(state) {
        Ok(v) => v,
        Err(x) => return models.iter().filter(|m| e.phys_edits.contains_key(*m)).map(|m| format!("physics of {m} not tuned again: {x}")).collect(),
    };
    let mut notes = Vec::new();
    for m in models {
        let Some(p) = e.phys_edits.get(m) else { continue };
        let redone = physics::retune(&v, m, &p.settings);
        let written = match redone {
            Ok(Some(x)) => put(state, of, |g| drop(g.phys_edits.insert(m.clone(), x))),
            Ok(None) => put(state, of, |g| drop(g.phys_edits.remove(m))),
            Err(physics::NotTuned::NoFit(x)) => {
                notes.push(format!("physics of {m} dropped, it no longer applies: {x}"));
                put(state, of, |g| drop(g.phys_edits.remove(m)))
            }
            Err(physics::NotTuned::Unread(x)) => {
                notes.push(format!("physics of {m} not tuned again, save it once more on the Physics page: {x}"));
                Ok(())
            }
        };
        if written.is_err() {
            break;
        }
    }
    notes
}

/// Puts back menu camera points an earlier build moved in mod number `of`; also returns the physics that no longer fit.
fn repair_menu_cameras(layers: &Layers, state: &AppState, of: u64, model: &str) -> (Option<CameraReport>, Vec<String>) {
    // A swapped model is packed as the swap brought it.
    let e = state.edits();
    if e.model_edits.contains_key(model) {
        return (None, vec![]);
    }
    let failed = |e: String| (Some(CameraReport { error: Some(e), ..Default::default() }), vec![]);
    let Some(base) = layers.base() else { return failed("no game files are linked, so there is nothing to compare them with".into()) };
    let Some(game) = base.get(model) else { return (None, vec![]) };
    let (game, mine) = match (base.read(game), layers.read(model)) {
        (Ok(g), Ok(m)) => (g, m),
        (Err(e), _) | (_, Err(e)) => return failed(e.to_string()),
    };
    let r = match dl_vfx::anim::restore_menu_cameras(&mine, &game) {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    let mut dropped = vec![];
    // The report is always about the bytes that get packed.
    let stored = e.clip_edits.get(model);
    if r.bytes.as_deref() != stored.map(|b| &b[..]) {
        {
            let put = put(state, of, |g| match r.bytes {
                Some(fixed) => drop(g.clip_edits.insert(model.to_string(), fixed.into())),
                None => drop(g.clip_edits.remove(model)),
            });
            if put.is_err() {
                return (None, vec![]);
            }
        }
        dropped = retune_physics(state, of, &[model.to_string()]);
        held(&state.preview_cache).clear();
    }
    let report = CameraReport { changed: r.repaired, skipped: r.skipped, unread: r.unread, error: None };
    ((report != CameraReport::default()).then_some(report), dropped)
}

/// Every hero with an animation graph, the ones the opened mod changes first.
#[tauri::command(async)]
fn anim_heroes(state: State<AppState>) -> Result<Vec<AnimHero>, String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let mut out = Vec::new();
    for (_, e) in layers.entries() {
        let p = e.path();
        if !(p.starts_with(dl_data::newest().paths.animation.hero_graph.as_str()) && p.ends_with(".vnmgraph_c")) {
            continue;
        }
        let Ok(b) = layers.read(p) else { continue };
        let Some((skeleton, variation)) = dl_vfx::anim::graph_skeleton(&b) else { continue };
        let model = graph_model(&state, &layers, p, &skeleton);
        let in_mod = model.as_ref().map(|m| layers.top().entries().iter().any(|x| x.path() == m)).unwrap_or(false);
        let (cameras, physics_dropped) = match (in_mod, &model) {
            (true, Some(m)) => repair_menu_cameras(&layers, &state, of, m),
            _ => (None, vec![]),
        };
        out.push(AnimHero { variation, skeleton, model, in_mod, cameras, physics_dropped });
    }
    out.sort_by(|a, b| b.in_mod.cmp(&a.in_mod).then(a.variation.cmp(&b.variation)));
    out.dedup_by(|a, b| a.variation == b.variation);
    Ok(out)
}

#[derive(Serialize)]
struct AnimGraphRow {
    path: String,
    /// `hero_ui`, `hero_melee`, ... (with the variation's suffix, e.g. `hero_aim (ooc)`).
    name: String,
    edited: usize,
    /// What plays it: `Idle`, `HasPath`, `Reload`, ...
    roles: Vec<String>,
    helper: bool,
    /// Other heroes a change reaches too.
    shared: Vec<String>,
}

/// The animation graphs one hero plays, those of its helpers too.
#[tauri::command(async)]
fn anim_graphs(variation: String, state: State<AppState>) -> Result<Vec<AnimGraphRow>, String> {
    let layers = open_archive(&state)?;
    let edits = state.edits().anim_edits;
    let row = |g: &anim_graphs::HeroGraph| AnimGraphRow {
        path: g.path.clone(),
        name: g.name.clone(),
        edited: edits.get(&g.path).map_or(0, |e| e.swaps.len()),
        roles: g.roles.clone(),
        helper: g.helper,
        shared: g.shared.clone(),
    };
    Ok(all_graphs(&state, &layers).of_hero(&variation).iter().map(row).collect())
}

fn all_graphs(state: &AppState, layers: &Arc<Layers>) -> Arc<anim_graphs::AnimGraphs> {
    let models = anim_models(state, layers);
    let mut g = held(&state.anim_graphs);
    if let Some((_, all)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return all.clone();
    }
    let all = Arc::new(anim_graphs::AnimGraphs::read(layers, &models));
    *g = Some((layers.clone(), all.clone()));
    all
}

#[derive(Serialize)]
struct AnimGraphView {
    info: dl_vfx::anim::GraphInfo,
    /// Original clip -> the clip it plays now.
    swaps: std::collections::BTreeMap<String, String>,
    /// Slot -> loop choice the user changed.
    loops: std::collections::BTreeMap<usize, bool>,
    /// Slots that take only clips that play by themselves, not additive ones.
    own_pose: Vec<usize>,
    /// The model that moves with the graph's skeleton, when there is one: a hero's helper has its own.
    model: Option<String>,
}

/// One graph's clip slots (as the original file has them) and the user's swaps.
#[tauri::command(async)]
fn anim_graph(path: String, state: State<AppState>) -> Result<AnimGraphView, String> {
    let layers = open_archive(&state)?;
    let b = layers.read(&path).map_err(|e| format!("{path}: {e}"))?;
    let info = dl_vfx::anim::graph_info(&b)?;
    let (swaps, loops) = state.edits().anim_edits.get(&path).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default();
    let own_pose = if is_menu(&path) {
        let game = game_graph(&layers, &path);
        let own = |s: &dl_vfx::anim::GraphSlot| game.as_ref().and_then(|g| g.slots.get(s.index)).map_or(&s.clip, |g| &g.clip).clone();
        let skel = read_skeleton(&layers, &info.skeleton).ok();
        let file = |s: &dl_vfx::anim::GraphSlot| skel.as_ref().and_then(|k| slot_clip(&layers, &format!("{}_c", own(s)), k));
        info.slots.iter().filter(|s| takes_only_poses(file(s).as_deref())).map(|s| s.index).collect()
    } else {
        Vec::new()
    };
    let model = graph_model(&state, &layers, &path, &info.skeleton);
    Ok(AnimGraphView { info, swaps, loops, own_pose, model })
}

#[derive(Serialize)]
struct AnimClip {
    /// As graphs name it: `models/.../clips/x.vnmclip`.
    clip: String,
    name: String,
    duration: f32,
    frames: u32,
    additive: bool,
    /// Most the clip turns the head away from rest relative to the neck (degrees).
    head_turn: Option<f32>,
    /// The user spread this clip's neck turn out (see `anim_soften`).
    softened: bool,
    /// Old-format animation built into the hero's model (not a clip file yet): its name there.
    /// Using it in a graph turns it into a clip file at `clip`.
    embedded: Option<String>,
    /// The 3D viewer finds it with the model the page shows.
    viewable: bool,
}

fn anim_models(state: &AppState, layers: &Arc<Layers>) -> Arc<anim_models::AnimModels> {
    let mut g = held(&state.anim_models);
    if let Some((_, m)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return m.clone();
    }
    let m = Arc::new(anim_models::AnimModels::read(layers));
    *g = Some((layers.clone(), m.clone()));
    m
}

/// The model of a skeleton no model names is the one beside it.
fn beside(layers: &Layers, skeleton: &str) -> Option<String> {
    skeleton.strip_suffix(".vnmskel").map(|m| format!("{m}.vmdl_c")).filter(|m| layers.contains(m))
}

fn model_of(state: &AppState, layers: &Arc<Layers>, skeleton: &str) -> Option<String> {
    anim_models(state, layers).of_skeleton(skeleton).map(String::from).or_else(|| beside(layers, skeleton))
}

fn graph_model(state: &AppState, layers: &Arc<Layers>, graph: &str, skeleton: &str) -> Option<String> {
    anim_models(state, layers).of_graph(graph, skeleton).map(String::from).or_else(|| beside(layers, skeleton))
}

/// The clip files made for the skeletons a model names.
fn clips_of_model(state: &AppState, layers: &Arc<Layers>, model: &str) -> Vec<String> {
    let models = anim_models(state, layers);
    let skeletons = models.skeletons(model);
    if skeletons.is_empty() {
        return Vec::new();
    }
    let files = clip_files(state, layers);
    skeletons.iter().filter_map(|s| files.get(s)).flatten().cloned().collect()
}

/// What `head_turn` / `soften_neck` need for a skeleton: its NM bone names and its model's
/// rest rotations.
fn neck_data(layers: &Layers, skeleton: &str, model: &str) -> Option<(dl_vfx::anim::AnimSkeleton, std::collections::HashMap<String, dl_vfx::anim::AnimQuat>)> {
    let skel = read_skeleton(layers, skeleton).ok()?;
    let rest = dl_vfx::anim::rest_rotations(&layers.read(model).ok()?).ok()?;
    Some((skel, rest))
}

fn read_skeleton(layers: &Layers, skeleton: &str) -> Result<dl_vfx::anim::AnimSkeleton, String> {
    dl_vfx::anim::decode_skeleton(&layers.read(&format!("{skeleton}_c")).map_err(|e| format!("{skeleton}: {e}"))?)
}

/// Skeleton -> the clip files made for it, wherever they lie: a hero's clips are not always beside its skeleton.
type ClipFiles = std::collections::BTreeMap<String, Vec<String>>;

fn clip_files(state: &AppState, layers: &Arc<Layers>) -> Arc<ClipFiles> {
    let mut g = held(&state.clip_files);
    if let Some((_, files)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return files.clone();
    }
    // `x.vnmclip+non_additive.vnmclip_c` are compiler by-products of additive clips.
    let paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.ends_with(".vnmclip_c") && !p.contains(".vnmclip+")).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let mut files = ClipFiles::new();
    std::thread::scope(|s| {
        let of = |p: &&str| Some((dl_vfx::anim::clip_skeleton(&layers.read(p).ok()?)?, p.to_string()));
        let parts: Vec<_> =
            paths.chunks(paths.len().div_ceil(threads).max(1)).map(|part| s.spawn(move || part.iter().filter_map(of).collect::<Vec<_>>())).collect();
        for (skeleton, path) in parts.into_iter().filter_map(|t| t.join().ok()).flatten() {
            files.entry(skeleton).or_default().push(path);
        }
    });
    let files = Arc::new(files);
    *g = Some((layers.clone(), files.clone()));
    files
}

/// A clip of `skel`, to build another in its shape: one that plays on its own when there is any.
fn template_clip(state: &AppState, layers: &Arc<Layers>, skel: &dl_vfx::anim::AnimSkeleton) -> Option<Blob> {
    let mut fallback = None;
    for p in clip_files(state, layers).get(skel.id())? {
        let Some((b, m)) = layers.read(p).ok().and_then(|b| dl_vfx::anim::clip_meta(&b).ok().map(|m| (b, m))) else { continue };
        if !m.additive {
            return Some(b.into());
        }
        fallback.get_or_insert(b);
    }
    fallback.map(Into::into)
}

/// Clips that fit a skeleton: the files made for it, and the old-format animations in its model.
/// `model` is the one the page shows, when that is another.
#[tauri::command(async)]
fn anim_clips(skeleton: String, model: Option<String>, state: State<AppState>) -> Result<Vec<AnimClip>, String> {
    let layers = open_archive(&state)?;
    let dir = skeleton.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let source = model_of(&state, &layers, &skeleton);
    let neck = source.as_deref().and_then(|m| neck_data(&layers, &skeleton, m));
    // Two characters may share a folder (a hero and a small helper).
    // Leftovers of the game's own work name a skeleton that is not there: no clip fits.
    let Ok(own) = read_skeleton(&layers, &skeleton) else { return Ok(Vec::new()) };
    let e = state.edits();
    let (edited, soft, placed) = (e.clip_edits, e.soft_clips, e.placed_clips);
    let mut out: Vec<AnimClip> = Vec::new();
    let shown = model.or_else(|| source.clone()).unwrap_or_else(|| format!("{}.vmdl_c", skeleton.trim_end_matches(".vnmskel")));
    let found = anim_models(&state, &layers).skeletons(&shown).iter().any(|s| s.eq_ignore_ascii_case(&skeleton));
    let files = clip_files(&state, &layers);
    let paths = files.get(own.id()).map_or(&[][..], Vec::as_slice);
    // Of two clips of one name, the one beside the model keeps the plain name: as the viewer lists them.
    let folder = format!("{}/clips", shown.rsplit_once('/').map_or("", |(d, _)| d));
    let near: Vec<String> = View::new(layers.clone()).list_files(&folder, ".vnmclip_c");
    let elsewhere = dl_preview::clips_elsewhere(&shown, near.iter().map(|p| clip_stem(p).to_string()), paths);
    let near = paths.iter().filter(|p| near.contains(p)).map(|p| (clip_stem(p).to_string(), p, true));
    let paths: Vec<(String, &str, bool)> = near.map(|(n, p, v)| (n, p.as_str(), v)).chain(elsewhere.into_iter().map(|(n, p)| (n, p, found))).collect();
    for (name, p, viewable) in paths {
        let Ok(original) = layers.read(p) else { continue };
        let Ok(m) = dl_vfx::anim::clip_meta(&original) else { continue };
        let b = edited.get(p).map_or(&original[..], |x| &x[..]);
        let head_turn = neck.as_ref().and_then(|(sk, rest)| dl_vfx::anim::head_turn(b, sk, rest));
        out.push(AnimClip {
            clip: p.trim_end_matches("_c").to_string(),
            name,
            duration: m.duration,
            frames: m.frames,
            additive: m.additive,
            head_turn,
            softened: soft.contains(p),
            embedded: None,
            viewable,
        });
    }
    // Old-format animations inside the hero's model: usable once turned into clip files.
    // Without any clip file there is nothing to give a new one its shape.
    if let Some(model) = source.filter(|_| !out.is_empty()) {
        if let Ok(vm) = layers.read(&model) {
            let playable: Option<std::collections::BTreeSet<String>> = (shown != model)
                .then(|| layers.read(&shown).map_or_else(|_| Default::default(), |b| dl_vfx::anim::embedded_names(&b).into_iter().map(|x| x.0).collect()));
            let taken: std::collections::BTreeSet<String> = out.iter().map(|c| c.name.clone()).collect();
            for (name, duration, additive) in dl_vfx::anim::embedded_names(&vm) {
                let file = if taken.contains(&name) { format!("{name}_legacy") } else { name.clone() };
                let path = format!("{dir}/{}/{file}.vnmclip_c", dl_data::newest().paths.animation.clips);
                let copy = || placed.iter().find(|(_, from)| from.0 == path).and_then(|(copy, _)| edited.get(copy));
                let head_turn = edited.get(&path).or_else(copy).and_then(|b| neck.as_ref().and_then(|(sk, rest)| dl_vfx::anim::head_turn(b, sk, rest)));
                out.push(AnimClip {
                    clip: path.trim_end_matches("_c").to_string(),
                    name: file,
                    duration,
                    frames: 0,
                    additive,
                    head_turn,
                    softened: soft.contains(&path),
                    viewable: playable.as_ref().is_none_or(|p| p.contains(&name)),
                    embedded: Some(name),
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Spread a clip's head turn over the neck and upper spine (`on`), or put the clip back.
/// The head still faces the same way; a bare neck no longer wrings at one spot.
#[tauri::command(async)]
fn anim_soften(skeleton: String, clip: String, on: bool, embedded: Option<String>, state: State<AppState>) -> Result<Option<f32>, String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let path = format!("{}_c", clip.trim_end_matches("_c"));
    let model = model_of(&state, &layers, &skeleton);
    let (skel, rest) = model.and_then(|m| neck_data(&layers, &skeleton, &m)).ok_or("could not read this hero's skeleton or model")?;
    let out = match &embedded {
        Some(name) => converted(&state, &layers, &skeleton, name, None, on)?,
        None if on => dl_vfx::anim::soften_neck(&game_clip(&layers, &path)?, &skel, &rest, 0.35)?.into(),
        None => game_clip(&layers, &path)?,
    };
    let turn = dl_vfx::anim::head_turn(&out, &skel, &rest);
    change(&state, of, |e| {
        if on {
            e.soft_clips.insert(path.clone());
        } else {
            e.soft_clips.remove(&path);
        }
        if on || embedded.is_some() {
            e.clip_edits.insert(path.clone(), out);
        } else {
            e.clip_edits.remove(&path);
        }
        if let Some(name) = embedded {
            e.converted.insert(path.clone(), name);
        }
        drop_unused_copies(e);
        refresh_placed(&state, &layers, e, &path)
    })?;
    Ok(turn)
}

/// Runs `f` on the edits of mod number `of` and keeps what it did only when it succeeds.
fn change<T>(state: &AppState, of: u64, f: impl FnOnce(&mut Edits) -> Result<T, String>) -> Result<T, String> {
    let mut g = state.edits_of(of)?;
    let mut e = g.clone();
    let r = f(&mut e)?;
    *g = e;
    held(&state.history.steps).edited();
    Ok(r)
}

/// Runs `f` on the edits of mod number `of`, the one its command began on; what it wrote is unsaved.
fn put<T>(state: &AppState, of: u64, f: impl FnOnce(&mut Edits) -> T) -> Result<T, String> {
    let mut g = state.edits_of(of)?;
    let r = f(&mut g);
    held(&state.history.steps).edited();
    Ok(r)
}

/// A game clip as the game has it (an opened mod may hold an edited copy from an earlier
/// build; edits always start from the game's file).
fn game_clip(layers: &Arc<Layers>, path: &str) -> Result<Blob, String> {
    View::new(layers.clone()).game(path).map_err(|e| format!("{path}: {e}"))
}

/// Rebuild the placed copies of `source` from what it is now (softened or not).
fn refresh_placed(state: &AppState, layers: &Arc<Layers>, e: &mut Edits, source: &str) -> Result<(), String> {
    let placed: Vec<_> = e.placed_clips.iter().filter(|(_, from)| from.0 == source).map(|(copy, from)| (copy.clone(), from.clone())).collect();
    for (copy, (_, slot, skeleton)) in placed {
        let reference = game_clip(layers, &slot)?;
        let out = if let Some(name) = e.converted.get(source) {
            converted(state, layers, &skeleton, name, Some(&reference), e.soft_clips.contains(source))?
        } else {
            let src = match e.clip_edits.get(source).cloned() {
                Some(b) => b,
                None => game_clip(layers, source)?,
            };
            dl_vfx::anim::place_clip(&src, &reference, &read_skeleton(layers, &skeleton)?)?.into()
        };
        e.clip_edits.insert(copy, out);
    }
    Ok(())
}

/// The clip a graph slot plays in the game itself, for the slot that plays `original` in the
/// opened mod. A mod that already swapped the slot (or a pack opened from an earlier test)
/// would otherwise hand its own converted clip back as the template and position reference.
fn game_slot_clip(layers: &Layers, graph: &str, original: &str) -> String {
    let game = game_graph(layers, graph);
    let mine = layers.read(graph).ok().and_then(|b| dl_vfx::anim::graph_info(&b).ok());
    let idx = mine.and_then(|m| m.slots.iter().find(|s| s.clip.eq_ignore_ascii_case(original)).map(|s| s.index));
    game.zip(idx).and_then(|(g, i)| g.slots.into_iter().find(|s| s.index == i)).map_or_else(|| original.to_string(), |s| s.clip)
}

/// A slot's own clip in the game. Some slots name one the game does not ship, an empty one or another character's:
/// nothing to stand in for.
fn slot_clip(layers: &Arc<Layers>, path: &str, skel: &dl_vfx::anim::AnimSkeleton) -> Option<Blob> {
    game_clip(layers, path).ok().filter(|b| dl_vfx::anim::clip_meta(b).is_ok_and(|m| m.skeleton == skel.id()))
}

fn game_graph(layers: &Layers, graph: &str) -> Option<dl_vfx::anim::GraphInfo> {
    let base = layers.base()?;
    dl_vfx::anim::graph_info(&base.read(base.get(graph)?).ok()?).ok()
}

/// Make a graph slot play another clip (`new` = None puts the original back). Always rebuilt
/// from the original file with every swap of that graph.
#[tauri::command(async)]
fn anim_swap(
    graph: String,
    original: String,
    new: Option<String>,
    embedded: Option<String>,
    skeleton: Option<String>,
    state: State<AppState>,
) -> Result<usize, String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let b = layers.read(&graph).map_err(|e| format!("{graph}: {e}"))?;
    let new = new.filter(|n| !n.eq_ignore_ascii_case(&original));
    let slot = format!("{}_c", game_slot_clip(&layers, &graph, &original).trim_end_matches("_c"));
    // The game plays nothing where a clip of another skeleton sits.
    let sk = dl_vfx::anim::graph_info(&b)?.skeleton;
    let skel = read_skeleton(&layers, &sk);
    let slot_file = skel.as_ref().ok().and_then(|s| slot_clip(&layers, &slot, s));
    let foreign = |n: &str| format!("\"{}\" is made for another character, so it can't play here. Pick one from the list.", clip_stem(n));
    let (mut made, mut copy) = (None, None);
    if let Some(n) = &new {
        let source = format!("{}_c", n.trim_end_matches("_c"));
        if skeleton.is_some_and(|s| !s.eq_ignore_ascii_case(&sk)) {
            return Err(foreign(n));
        }
        let adds = if let Some(name) = &embedded {
            made = Some((source.clone(), name.clone()));
            embedded_adds(&state, &layers, &sk, name)
        } else {
            let meta = dl_vfx::anim::clip_meta(&game_clip(&layers, &source)?)?;
            if skel.map_err(|_| "The game has no skeleton for this graph, so no clip can play here.")?.id() != meta.skeleton {
                return Err(foreign(n));
            }
            meta.additive
        };
        let placed = slot_copy(&graph, slot_file.as_deref(), n, adds, embedded.is_some())?;
        copy = placed.then(|| (format!("{}_c", placed_copy_name(&original, n)), (source, slot, sk.clone())));
    }
    change(&state, of, |e| {
        if let Some((path, name)) = made {
            if copy.is_none() {
                let clip = converted(&state, &layers, &sk, &name, None, e.soft_clips.contains(&path))?;
                e.clip_edits.insert(path.clone(), clip);
            }
            e.converted.insert(path, name);
        }
        let source = copy.as_ref().map(|(_, from)| from.0.clone());
        if let Some((path, from)) = copy {
            e.soft_clips.remove(&path);
            e.placed_clips.insert(path, from);
        }
        let (mut swaps, loops) = e.anim_edits.get(&graph).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default();
        match new {
            Some(n) => swaps.insert(original, n),
            None => swaps.remove(&original),
        };
        let n = swaps.len();
        store_graph_edit(e, graph, &b, swaps, loops)?;
        drop_unused_copies(e);
        if let Some(s) = source {
            refresh_placed(&state, &layers, e, &s)?;
        }
        Ok(n)
    })
}

/// Whether the model's old-format animation `name` only adds motion.
fn embedded_adds(state: &AppState, layers: &Arc<Layers>, skeleton: &str, name: &str) -> bool {
    let model = model_of(state, layers, skeleton).and_then(|m| layers.read(&m).ok());
    model.is_some_and(|vm| dl_vfx::anim::embedded_names(&vm).iter().any(|(n, _, adds)| *adds && n == name))
}

/// Whether the slot gets its own placed copy of `clip`. One that only adds motion is refused where a pose is needed.
fn slot_copy(graph: &str, slot_file: Option<&[u8]>, clip: &str, adds: bool, embedded: bool) -> Result<bool, String> {
    if adds && is_menu(graph) && takes_only_poses(slot_file) {
        return Err(format!(
            "\"{}\" only adds motion on top of another animation, so it can't play here by itself. Pick one without the \"additive\" tag.",
            clip_stem(clip)
        ));
    }
    // Where a slot's own clip stands the hero is framed: what plays there gets a copy that stands the same.
    Ok(slot_file.is_some() && !adds && (embedded || is_menu(graph)))
}

/// The model's old-format animation `name` as a clip that stands where `slot` does; without a slot, in the shape of any clip.
fn converted(state: &AppState, layers: &Arc<Layers>, skeleton: &str, name: &str, slot: Option<&[u8]>, soft: bool) -> Result<Blob, String> {
    let skel = read_skeleton(layers, skeleton)?;
    let any = if slot.is_none() { template_clip(state, layers, &skel) } else { None };
    let template = slot.or(any.as_deref()).ok_or("this hero has no clip files to start from")?;
    let model = model_of(state, layers, skeleton).ok_or("no model of this hero was found")?;
    let vm = layers.read(&model).map_err(|e| format!("{model}: {e}"))?;
    let clip = dl_vfx::anim::clip_from_embedded(template, &skel, &vm, name)?;
    if !soft {
        return Ok(clip.into());
    }
    Ok(dl_vfx::anim::soften_neck(&clip, &skel, &dl_vfx::anim::rest_rotations(&vm)?, 0.35)?.into())
}

fn is_menu(graph: &str) -> bool {
    graph.contains(dl_data::newest().paths.animation.menu_graph.as_str())
}

/// A menu slot shows the hero by itself, unless its own clip already only adds motion.
fn takes_only_poses(own: Option<&[u8]>) -> bool {
    !own.and_then(|b| dl_vfx::anim::clip_meta(b).ok()).is_some_and(|m| m.additive)
}

fn clip_stem(clip: &str) -> &str {
    clip.rsplit('/').next().unwrap_or(clip).trim_end_matches("_c").trim_end_matches(".vnmclip")
}

/// Placed copies no graph plays any more go, and converted clips nothing plays or softened.
fn drop_unused_copies(e: &mut Edits) {
    let played: std::collections::BTreeSet<String> =
        e.anim_edits.values().flat_map(|a| &a.swaps).map(|(slot, clip)| copy_or_clip(&e.placed_clips, slot, clip) + "_c").collect();
    let gone: Vec<String> = e.placed_clips.keys().filter(|k| !played.contains(*k)).cloned().collect();
    for k in gone {
        e.placed_clips.remove(&k);
        e.clip_edits.remove(&k);
    }
    let idle: Vec<String> = e.converted.keys().filter(|k| !played.contains(*k) && !e.soft_clips.contains(*k)).cloned().collect();
    for k in idle {
        e.clip_edits.remove(&k);
        if !e.placed_clips.values().any(|from| from.0 == k) {
            e.converted.remove(&k);
        }
    }
}

/// What a slot that is to play `clip` names: the copy placed for it, else the clip itself.
fn copy_or_clip(placed: &std::collections::BTreeMap<String, (String, String, String)>, slot: &str, clip: &str) -> String {
    let copy = placed_copy_name(slot, clip);
    if placed.contains_key(&format!("{copy}_c")) {
        copy
    } else {
        clip.trim_end_matches("_c").to_owned()
    }
}

/// Where a clip's copy for one slot goes: `<clip>__at_<slot clip>.vnmclip` beside the clip. A slot clip of another
/// folder keeps the folder's name, or two slots could share a copy.
fn placed_copy_name(orig: &str, n: &str) -> String {
    let (dir, _) = n.rsplit_once('/').unwrap_or_default();
    let (of, _) = orig.rsplit_once('/').unwrap_or_default();
    let folder = if of.eq_ignore_ascii_case(dir) { String::new() } else { format!("{}_", of.rsplit('/').next().unwrap_or(of)) };
    format!("{dir}/{}__at_{folder}{}.vnmclip", clip_stem(n), clip_stem(orig))
}

/// Rebuild a graph from its original file with the user's swaps and loop choices.
fn store_graph_edit(
    e: &mut Edits,
    graph: String,
    original: &[u8],
    swaps: std::collections::BTreeMap<String, String>,
    loops: std::collections::BTreeMap<usize, bool>,
) -> Result<(), String> {
    let (edits, placed) = (&mut e.anim_edits, &e.placed_clips);
    if swaps.is_empty() && loops.is_empty() {
        edits.remove(&graph);
        return Ok(());
    }
    let pairs: Vec<(String, String)> = swaps.iter().map(|(a, b)| (a.clone(), copy_or_clip(placed, a, b))).collect();
    let mut bytes = dl_vfx::anim::swap_clips(original, &pairs)?;
    for (&slot, &on) in &loops {
        bytes = dl_vfx::anim::set_slot_looping(&bytes, slot, on)?;
    }
    edits.insert(graph, AnimEdit { swaps, loops, bytes: bytes.into() });
    Ok(())
}

/// A loop choice goes to every slot that loops with this one; the game's own value drops them all.
fn choose_loop(loops: &mut std::collections::BTreeMap<usize, bool>, game: &dl_vfx::anim::GraphSlot, on: Option<bool>) {
    for &s in std::iter::once(&game.index).chain(&game.linked) {
        match on.filter(|v| *v != game.looping) {
            Some(v) => loops.insert(s, v),
            None => loops.remove(&s),
        };
    }
}

/// Make a graph slot loop or play once (`on` = None puts back what the game has).
#[tauri::command(async)]
fn anim_loop(graph: String, slot: usize, on: Option<bool>, state: State<AppState>) -> Result<(), String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let b = layers.read(&graph).map_err(|e| format!("{graph}: {e}"))?;
    let info = dl_vfx::anim::graph_info(&b)?;
    let game = info.slots.get(slot).ok_or("no such slot")?;
    change(&state, of, |e| {
        let (swaps, mut loops) = e.anim_edits.get(&graph).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default();
        choose_loop(&mut loops, game, on);
        store_graph_edit(e, graph, &b, swaps, loops)
    })
}

/// Drop animation swaps (`None` = all graphs). Says which physics edits built on them had to go, and why.
#[tauri::command]
fn anim_revert(graph: Option<String>, state: State<AppState>) -> Result<Vec<String>, String> {
    let of = state.mod_no();
    let Some(x) = graph else {
        let repaired = put(&state, of, |e| {
            let repaired: Vec<String> = e.clip_edits.keys().filter(|p| p.ends_with(".vmdl_c")).cloned().collect();
            e.anim_edits.clear();
            e.clip_edits.clear();
            e.soft_clips.clear();
            e.converted.clear();
            e.placed_clips.clear();
            repaired
        })?;
        // Physics built on a repaired model follows it back.
        let notes = retune_physics(&state, of, &repaired);
        held(&state.preview_cache).clear();
        return Ok(notes);
    };
    put(&state, of, |e| {
        e.anim_edits.remove(&x);
        drop_unused_copies(e);
        Vec::new()
    })
}

// ---------------------------------------------------------------------------------------
// Test in game: pack into the game's addons folder and start Deadlock.

#[derive(Serialize)]
struct AddonPak {
    name: String,
    bytes: u64,
    /// A pack this app installed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mine: bool,
}

#[derive(Serialize)]
struct AddonsInfo {
    /// `.../game/citadel/addons`, if the game was found.
    dir: Option<String>,
    /// The game's gameinfo.gi loads the addons folder.
    enabled: bool,
    /// `pakNN_dir.vpk` files already there.
    paks: Vec<AddonPak>,
    /// Pak -> the files kept of what stood there before, the first one first.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    backups: std::collections::BTreeMap<String, Vec<backups::Backup>>,
    /// The paks whose file from before Deadforge is in no backup.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lost: Vec<String>,
    /// Older packs that are kept only for saved changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    for_saves: Option<backups::ForSaves>,
    /// Saves of the opened mod that were set aside.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    asides: Vec<extra::Aside>,
    /// The VPK you opened, when it is one of those.
    opened: Option<String>,
    /// The VPK you opened.
    vpk: String,
    /// It is the game's own archive: only the edits are packed.
    game: bool,
    /// First free `pakNN_dir.vpk` name.
    free: Option<String>,
    /// Deadlock is running (it only reads addons when it starts).
    running: bool,
    #[serde(flatten)]
    edits: EditCounts,
}

/// The changes waiting to be packed, as a person counts them.
#[derive(Serialize)]
struct EditCounts {
    voice_edits: usize,
    /// Recoloured or hidden effect files.
    vfx_edits: usize,
    /// Pictures, titles and names; a patched material with its textures is one.
    tex_edits: usize,
    /// Graphs with swapped clips or changed looping.
    anim_edits: usize,
    /// Clips changed themselves; the copies a swap makes belong to the swap.
    clip_edits: usize,
    /// Models with their camera points put back.
    camera_edits: usize,
    model_edits: usize,
    phys_edits: usize,
    /// Abilities that play an effect of the mod's own.
    data_edits: usize,
}

impl EditCounts {
    fn of(e: &Edits) -> EditCounts {
        let patched: std::collections::BTreeSet<&String> = e.mat_edits.values().flat_map(|m| &m.textures).collect();
        let models = e.clip_edits.keys().filter(|p| p.ends_with(".vmdl_c")).count();
        let copies = e.clip_edits.keys().filter(|p| e.placed_clips.contains_key(*p) && !e.soft_clips.contains(*p)).count();
        EditCounts {
            voice_edits: e.voice_edits.len(),
            vfx_edits: e.vfx_edits.len(),
            tex_edits: select::edit_count(e.tex_edits.keys().filter(|p| !patched.contains(p))) + e.mat_edits.len(),
            anim_edits: e.anim_edits.len(),
            clip_edits: e.clip_edits.len() - models - copies,
            camera_edits: models,
            model_edits: e.model_edits.len(),
            phys_edits: e.phys_edits.len(),
            data_edits: e.data_edits.values().map(|x| x.names.len()).sum(),
        }
    }

    fn total(&self) -> usize {
        self.voice_edits
            + self.vfx_edits
            + self.tex_edits
            + self.anim_edits
            + self.clip_edits
            + self.camera_edits
            + self.model_edits
            + self.phys_edits
            + self.data_edits
    }
}

/// Whether the install around `dir` (its `game/citadel/addons`) mounts it as a `GAME` search path.
fn reads_addons(dir: &std::path::Path) -> bool {
    let root = dir.parent().and_then(std::path::Path::parent).and_then(std::path::Path::parent);
    let install = root.and_then(|r| dl_game::GameInstall::at(r).ok());
    install.is_some_and(|g| g.reads_addons(&dl_game::gameinfo::Settings::default()).unwrap_or(false))
}

fn addons_dir(layers: &Layers) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(d) = seams::ADDONS.lock().ok().and_then(|g| g.clone()) {
        return Some(d);
    }
    // The game VPK lives in game/citadel; the opened mod may already sit in game/citadel/addons.
    let from_base = layers.base().and_then(|b| b.dir_path().parent()).map(|d| d.join("addons"));
    let from_top =
        layers.top().dir_path().parent().filter(|d| d.file_name().map(|n| n.eq_ignore_ascii_case("addons")).unwrap_or(false)).map(|d| d.to_path_buf());
    let own = layers.opened_game().then(|| layers.top().dir_path().parent().map(|d| d.join("addons"))).flatten();
    own.or(from_base).filter(|d| d.is_dir()).or(from_top)
}

/// The order the game searches addon paks in: on NTFS the lower number first.
fn in_search_order(paks: &mut [AddonPak]) {
    paks.sort_by_key(|p| dl_game::addons::parse_slot(&p.name));
}

fn is_pak_name(n: &str) -> bool {
    dl_game::addons::parse_slot(n).is_some()
}

#[derive(Serialize)]
struct LibraryPak {
    /// Where it is in addons: `pak05_dir.vpk`, or `_disabled/pak05_dir.vpk` when turned off.
    id: String,
    enabled: bool,
    name: String,
    bytes: u64,
    /// Last written, ms since 1970.
    modified: u64,
    /// Its files do not lie together.
    #[serde(skip_serializing_if = "Option::is_none")]
    torn: Option<torn::Torn>,
}

#[derive(Serialize)]
struct LibraryInfo {
    dir: Option<String>,
    paks: Vec<LibraryPak>,
}

/// The mods in the game's addons folder, newest first. Works without an opened mod: the
/// folder comes from the game VPK path the app remembers, or from where Steam installs it.
#[tauri::command(async)]
fn library_scan(game_vpk: Option<String>, state: State<AppState>) -> Result<LibraryInfo, String> {
    let from_game = game_vpk.map(std::path::PathBuf::from).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir());
    let from_open = open_archive(&state).ok().and_then(|l| addons_dir(&l));
    let from_steam = || {
        let here = std::env::current_dir().ok()?;
        dl_game::guess_game_vpk(&here).and_then(|p| p.parent().map(|d| d.join("addons"))).filter(|d| d.is_dir())
    };
    let Some(dir) = from_game.or(from_open).or_else(from_steam) else {
        return Ok(LibraryInfo { dir: None, paks: vec![] });
    };
    // While a mod is being moved, its files are in two places anyway.
    let still = state.files.try_lock();
    let list = |d: &std::path::Path, enabled: bool| -> Vec<LibraryPak> {
        let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
        rd.filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if !is_pak_name(&name) {
                    return None;
                }
                let m = e.metadata().ok()?;
                let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                let id = if enabled { name.clone() } else { format!("{DISABLED}/{name}") };
                Some(LibraryPak { id, enabled, name, bytes: m.len(), modified, torn: still.as_ref().ok().and_then(|_| torn::look(&dir, &e.path())) })
            })
            .collect()
    };
    let mut paks = list(&dir, true);
    paks.extend(list(&dir.join(DISABLED), false));
    paks.sort_by(|a, b| b.modified.cmp(&a.modified));
    Ok(LibraryInfo { dir: Some(dir.display().to_string()), paks })
}

/// Zip an installed mod (and its `_000` parts), ready to share.
#[tauri::command(async)]
fn library_export(dir: String, id: String, output: String) -> Result<u64, String> {
    let addons = std::path::PathBuf::from(&dir);
    let file = addons.join(&id);
    if id.contains("..") || !file.is_file() {
        return Err(format!("{id}: not found in the addons folder"));
    }
    let folder = file.parent().ok_or("bad path")?.to_path_buf();
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let slot = dl_game::addons::parse_slot(&name).ok_or_else(|| format!("{name}: not a pakNN_dir.vpk the game mounts"))?;
    let theirs = torn::parts_of_others(&addons, &file, false).map_err(|e| format!("{name} was not zipped. {e}."))?;
    let mut names = pak_files(&folder, &format!("{slot:02}"));
    names.retain(|n| !theirs.contains(&folder.join(n)));
    names.sort();
    let mut files = Vec::new();
    for n in names {
        let data = std::fs::read(folder.join(&n)).map_err(|e| format!("{n}: {e}"))?;
        files.push((n, data));
    }
    let out = std::path::Path::new(&output);
    write_stored_zip(out, &files)?;
    Ok(std::fs::metadata(out).map(|m| m.len()).unwrap_or(0))
}

/// Turned-off mods wait here, inside addons (the game only loads `pakNN_dir.vpk` files that
/// sit in addons itself).
const DISABLED: &str = "_disabled";

/// The files that make up pak `NN` in `dir`: `pakNN_dir.vpk` and any `pakNN_000.vpk` parts.
fn pak_files(dir: &std::path::Path, num: &str) -> Vec<String> {
    let pre = format!("pak{num}_");
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.to_ascii_lowercase().starts_with(&pre) && n.to_ascii_lowercase().ends_with(".vpk"))
                .collect()
        })
        .unwrap_or_default()
}

/// Moves all `files`, each from its first path to its second, or none of them.
fn move_all(files: &[(std::path::PathBuf, std::path::PathBuf)]) -> Result<(), String> {
    for (n, (from, to)) in files.iter().enumerate() {
        #[cfg(test)]
        seams::step();
        if let Err(e) = moves::move_new(from, to) {
            let name = from.file_name().unwrap_or_default().to_string_lossy();
            return Err(format!("could not move {name}: {}. {}", moves::why(&e), told_back(&move_back(&files[..n]))));
        }
    }
    #[cfg(test)]
    seams::step();
    Ok(())
}

/// Takes the move of `files` back. Returns those that could not be moved back, where they are now.
fn move_back(files: &[(std::path::PathBuf, std::path::PathBuf)]) -> Vec<std::path::PathBuf> {
    files.iter().rev().filter(|(from, to)| moves::move_new(to, from).is_err()).map(|(_, to)| to.clone()).collect()
}

fn told_back(stay: &[std::path::PathBuf]) -> String {
    let Some(stay) = backups::listing(stay) else { return "The mod is where it was".into() };
    format!("These files were moved already and could not be moved back: {stay}. Close the program that has them open, then look at the mod in the Library: it says what lies where")
}

/// What a switch did: the mod's new library id, and which files went where.
#[derive(Serialize)]
struct Toggled {
    id: String,
    moved: String,
}

/// Turn a mod off (move it to addons/_disabled) or on (move it back, to its old number when
/// that is free, else the first free one). The open mod stays open.
#[tauri::command(async)]
fn library_toggle<R: tauri::Runtime>(app: tauri::AppHandle<R>, dir: String, id: String, enable: bool, state: State<AppState>) -> Result<Toggled, String> {
    // No test touches the folder of a real game.
    if cfg!(not(test)) && deadlock_running() {
        return Err("Deadlock is running: close it first, it holds the mods open.".into());
    }
    let addons = std::path::PathBuf::from(&dir);
    #[cfg(test)]
    seams::not_the_games(&addons);
    let off = addons.join(DISABLED);
    let name = id.rsplit('/').next().unwrap_or(&id).to_string();
    if !is_pak_name(&name) {
        return Err(format!("{name} is not a pak file"));
    }
    let num = name[3..5].to_string();
    let (from, to) = if enable { (off.clone(), addons.clone()) } else { (addons.clone(), off.clone()) };
    let _one = held(&state.files);
    let was = from.join(&name);
    let open = open_archive(&state).ok().filter(|l| backups::same_place(&backups::opened_path(&state, l), &was));
    let what = if enable { "on" } else { "off" };
    if open.is_some_and(|l| held(&state.replaced).is_some() && !backups::in_one_file(l.top())) {
        return Err(format!(
            "{name} was not turned {what}: you have it open, it comes in several files, and your pack lies over it. Open it again, then turn it {what}."
        ));
    }
    std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    if let Some(t) = torn::look(&addons, &was) {
        let then = if t.ready { " Press \"Put it together\" on the mod first." } else { "" };
        return Err(format!("{name} was not turned {what}. {}{then}", t.text));
    }
    let theirs = torn::parts_of_others(&addons, &was, true).map_err(|e| format!("{name} was not turned {what}. {e}."))?;
    // Also by a part alone: it may belong to a backup.
    let taken = |n: &str| !pak_files(&to, n).is_empty();
    let new_num = if !taken(&num) { num.clone() } else { (1..=99).map(|n| format!("{n:02}")).find(|n| !taken(n)).ok_or("no free pak number left")? };
    let own = pak_files(&from, &num).into_iter().filter(|f| !theirs.contains(&from.join(f)));
    let files: Vec<_> = own.map(|f| (from.join(&f), to.join(format!("pak{new_num}{}", &f[5..])))).collect();
    move_all(&files).map_err(|e| format!("{name} was not turned {what}: Deadforge {e}."))?;
    let new_name = format!("pak{new_num}_dir.vpk");
    let now = to.join(&new_name);
    let save = saves::sum(&extra::save_dir_for(&was));
    let open = follow(&state, &was, &now).map_err(|e| {
        let stay = move_back(&files);
        // Where its list is, there the mod is.
        if stay.contains(&now) {
            // A save that is there already is weighed when the mod is opened: it can be read then.
            if !extra::save_dir_for(&now).exists() {
                let _ = extra::save_goes_along(&was, &now);
            }
            let there = backups::listing(&stay).unwrap_or_default();
            return format!("{name} is turned {what}, but it could not be read there ({e}), and these files could not be moved back: {there}. Close the program that has them open.");
        }
        format!("{name} was not turned {what}: it could not be read after the move ({e}). {}.", told_back(&stay))
    })?;
    let along = extra::save_goes_along(&was, &now);
    if open {
        extra::save_moved(&state, save, &now);
        let _ = app.emit("mod-moved", now.display().to_string());
    }
    along.map_err(|e| format!("{name} was moved to {new_name}, but not its saved changes: {e}"))?;
    let moved = format!("Turned {what}. {}", torn::moved(&files));
    Ok(Toggled { id: if enable { new_name } else { format!("{DISABLED}/{new_name}") }, moved })
}

/// Moves the files of a mod that lies in two places together, as `library_scan` told. Returns what was moved.
#[tauri::command(async)]
fn library_put_together(dir: String, id: String, state: State<AppState>) -> Result<String, String> {
    if cfg!(not(test)) && deadlock_running() {
        return Err("Deadlock is running: close it first, it holds the mods open.".into());
    }
    let pak = packing::library_pak(&dir, &id)?;
    let _one = held(&state.files);
    torn::put_together(std::path::Path::new(&dir), &pak)
}

/// The file at `was` is at `now`: when it is the open mod, the edits go on there. False when it is not.
fn follow(state: &AppState, was: &std::path::Path, now: &std::path::Path) -> Result<bool, String> {
    let open = follow_open(state, was, now)?;
    let mut packed = held(&state.packed);
    let old = packed.keys().find(|p| backups::same_place(p, was)).cloned();
    if let Some(w) = old.and_then(|p| packed.remove(&p)) {
        packed.insert(now.to_path_buf(), w);
    }
    Ok(open)
}

fn follow_open(state: &AppState, was: &std::path::Path, now: &std::path::Path) -> Result<bool, String> {
    loop {
        let Some(cur) = held(&state.vpk).clone() else { return Ok(false) };
        if !backups::same_place(&backups::opened_path(state, &cur), was) {
            return Ok(false);
        }
        if let Some(r) = held(&state.replaced).as_mut() {
            // What is shown is its backup, which stays where it is.
            r.opened = now.to_path_buf();
            return Ok(true);
        }
        if read_opened_again(state, &cur, now)? {
            return Ok(true);
        }
    }
}

/// The author's Ko-fi page, in the default browser. A fixed address: the page can't open others.
#[tauri::command]
fn open_kofi() -> Result<(), String> {
    std::process::Command::new("explorer").arg("https://ko-fi.com/ceerel").spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Start Deadlock through Steam. `Ok(false)` when it is already running.
#[tauri::command]
fn start_game() -> Result<bool, String> {
    if deadlock_running() {
        return Ok(false);
    }
    let url = format!("steam://rungameid/{}", dl_game::APP_ID);
    std::process::Command::new("explorer").arg(&url).spawn().map_err(|e| format!("could not start Steam: {e}"))?;
    Ok(true)
}

fn deadlock_running() -> bool {
    let exe = dl_data::newest().paths.install.exe.as_str();
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/FI", &format!("IMAGENAME eq {exe}"), "/NH"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(exe)).unwrap_or(false)
}

#[tauri::command(async)]
fn game_addons(state: State<AppState>) -> Result<AddonsInfo, String> {
    let layers = open_archive(&state)?;
    let opened = backups::opened_path(&state, &layers);
    let mut info = AddonsInfo {
        dir: None,
        enabled: false,
        paks: vec![],
        backups: Default::default(),
        lost: vec![],
        for_saves: None,
        asides: extra::asides(&opened),
        opened: None,
        vpk: opened.display().to_string(),
        game: layers.opened_game(),
        free: None,
        running: deadlock_running(),
        edits: EditCounts::of(&state.edits()),
    };
    let Some(dir) = addons_dir(&layers) else { return Ok(info) };
    info.enabled = reads_addons(&dir);
    let packs = backups::Packs::read(&dir.join("pak01_dir.vpk"));
    info.paks = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            is_pak_name(&name).then(|| AddonPak { bytes: e.metadata().map(|m| m.len()).unwrap_or(0), name, mine: packs.has(&state, &e.path()) })
        })
        .collect();
    in_search_order(&mut info.paks);
    info.opened = info.paks.iter().find(|p| is_same_file(&dir.join(&p.name), &opened)).map(|p| p.name.clone());
    let every = || (1..=99).map(|n| format!("pak{n:02}_dir.vpk"));
    info.free = every().find(|n| !info.paks.iter().any(|p| p.name.eq_ignore_ascii_case(n)));
    // Also of a pak that is gone.
    info.backups = every().map(|n| (backups::listed(&state, &packs, &dir.join(&n)), n)).filter(|(b, _)| !b.is_empty()).map(|(b, n)| (n, b)).collect();
    info.lost = info.backups.iter().filter(|(n, b)| packs.lost(&state, &dir.join(n), b)).map(|(n, _)| n.clone()).collect();
    info.for_saves = backups::for_saves(&state, &dir);
    info.dir = Some(dir.display().to_string());
    Ok(info)
}

/// Size and time of a file, to see whether it is still the one that was written.
type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(p: &std::path::Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// A file in addons as this app last left it, and the backup of what was there first.
#[derive(Clone)]
struct Packed {
    stamp: Stamp,
    /// This app wrote it.
    mine: bool,
    backup: Option<String>,
}

/// Keeps a copy of the file at `out` before it is replaced. This session's own pack needs none, unless edits lie on it: these (`base`) or saved ones.
fn keep_backup(state: &AppState, out: &std::path::Path, base: bool) -> Result<Option<String>, String> {
    if !out.exists() {
        return Ok(None);
    }
    let known = held(&state.packed).get(out).filter(|w| w.stamp == stamp(out)).cloned();
    if let Some(w) = known.filter(|w| !(w.mine && (base || backups::has_saves_on(out)))) {
        let there = w.backup.filter(|b| std::path::Path::new(b).is_file());
        if w.mine || there.is_some() {
            return Ok(there);
        }
    }
    let backup = Some(backups::keep(out)?.display().to_string());
    held(&state.packed).insert(out.to_path_buf(), Packed { stamp: stamp(out), mine: false, backup: backup.clone() });
    Ok(backup)
}

#[derive(Serialize)]
struct TestResult {
    path: String,
    files: usize,
    edited: usize,
    bytes: u64,
    /// Copies of effects in the mod that nothing starts any more.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// Effects of the mod left out because the game never plays them.
    #[serde(skip_serializing_if = "is_zero")]
    unplayed: usize,
    /// Its ability data is not the game's of today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    other_data: bool,
    /// Where the old file was kept, when one was replaced.
    backup: Option<String>,
    /// Where the files are kept that another program put there while this was packed.
    #[serde(skip_serializing_if = "Option::is_none")]
    late: Option<String>,
    /// Files that were not in our pack any more, because something had changed it, and that are in it again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    put_back: Vec<String>,
    /// Older packs of ours that were deleted from the backups.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dropped: Vec<String>,
    /// Why the pack could not be recorded as ours.
    #[serde(skip_serializing_if = "Option::is_none")]
    unrecorded: Option<String>,
    launched: bool,
}

/// Packs the opened mod with every edit into addons as `name`; over the opened file, the edits stay on the mod as it was.
#[tauri::command(async)]
fn test_in_game(
    name: String,
    launch: bool,
    omit_bundled_media: Option<bool>,
    leave_unplayed: Option<bool>,
    state: State<AppState>,
) -> Result<TestResult, String> {
    let _one = held(&state.files);
    let (of, layers, store) = state.now()?;
    if !is_pak_name(&name) {
        return Err("the name must look like pak05_dir.vpk (the game only loads pak01..pak99 from addons)".into());
    }
    let dir = addons_dir(&layers).ok_or("the game's addons folder was not found: open the game VPK too (Browser page)")?;
    #[cfg(test)]
    seams::not_the_games(&dir);
    let out = dir.join(&name);
    let opened = backups::opened_path(&state, &layers);
    let replacing_opened = is_same_file(&out, &opened);
    let omit = omit_bundled_media.unwrap_or(false);
    if omit && replacing_opened {
        // The opened mod would lose those files, and packing twice would lose its backup too.
        return Err("Leaving out voice and UI files would remove them from the mod you have open. Choose another pak name.".into());
    }
    let (edits, left_out) = effect_copy::without_left_over(&layers, &store);
    let only_edits = packs_only_edits(&layers, &edits, false)?;
    let omit = effect_names::omitted(&layers, &store, only_edits, omit, leave_unplayed.unwrap_or(false))?;
    let (unplayed, other_data) = (omit.effects.len(), omit.other_data);
    let base = replacing_opened && held(&state.replaced).is_none();
    // A save that was not restored keeps its own note.
    let noted = replacing_opened && !extra::has_unloaded_save(&state, &opened);
    let save_dir = extra::save_dir_for(&opened);
    let save = saves::sum(&save_dir);
    let seen = stamp(&out);
    let backup = keep_backup(&state, &out, base)?;
    let mut late = Vec::new();
    let original = if base { backup.clone().map(Into::into) } else { held(&state.replaced).as_ref().map(|r| r.original.clone()) };
    let mut unrecorded = None;
    let mut put_back = Vec::new();
    // Before the pack is there: a pack nobody noted could get its changes twice.
    let note = |pack: &VpkArchive| {
        let content = backups::content_of(pack);
        if replacing_opened && !base {
            put_back = backups::taken_out(&out, pack, layers.top());
        }
        let on = original.as_ref().filter(|_| noted);
        let noted = on.map_or(Ok(()), |b| backups::note_installed(&save_dir, content.clone(), &out, layers.top(), b, save));
        unrecorded = noted.and(backups::remember(content, &out, layers.top(), &opened)).err();
    };
    let place = |tmp: &std::path::Path| backups::put_over(tmp, &out, seen, &mut late).map_err(|e| format!("{}: {e}", out.display()));
    let wrote = write_pack_noted(&out, &layers, packed(edits), only_edits, omit, note, place);
    let (files, edited, bytes) = wrote.map_err(|e| backups::with_late(e, &late))?;
    held(&state.packed).insert(out.clone(), Packed { stamp: stamp(&out), mine: true, backup: backup.clone() });
    if replacing_opened {
        let _edits = held(&state.store);
        let mut r = held(&state.replaced);
        if state.mod_no() == of {
            if let Some(b) = backup.as_ref().filter(|_| base) {
                *r = Some(backups::Replaced { opened, original: b.into() });
            }
        }
    }
    let dropped = backups::drop_old(&state, &out);
    let mut launched = false;
    if launch {
        let url = format!("steam://rungameid/{}", dl_game::APP_ID);
        launched = std::process::Command::new("explorer").arg(&url).spawn().is_ok();
    }
    Ok(TestResult {
        path: out.display().to_string(),
        files,
        edited,
        bytes,
        left_out,
        unplayed,
        other_data,
        backup,
        late: backups::listing(&late),
        put_back,
        dropped,
        unrecorded,
        launched,
    })
}

// ---- Replacing a model ------------------------------------------------------------------

/// A source of a new model: a VPK, or a compiled `.vmdl_c` sitting in a folder tree
/// (`.../models/x/y.vmdl_c`, with its meshes and materials under the same root).
enum ModelSource {
    Vpk(VpkArchive),
    /// The file, its path as the game would name it, and the folders that could be its root.
    Loose {
        file: std::path::PathBuf,
        model: String,
        roots: Vec<std::path::PathBuf>,
    },
}

impl ModelSource {
    fn open(path: &str) -> Result<Self, String> {
        let p = std::path::Path::new(path);
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".vpk") {
            return VpkArchive::open(p).map(ModelSource::Vpk).map_err(|e| format!("{path}: {e}"));
        }
        if !lower.ends_with(".vmdl_c") {
            return Err("pick a compiled model (.vmdl_c) or a VPK".into());
        }
        if !p.is_file() {
            return Err(format!("{path}: file not found"));
        }
        let roots: Vec<std::path::PathBuf> = p.ancestors().skip(1).map(|a| a.to_path_buf()).collect();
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
#[tauri::command(async)]
fn model_sources(source: String) -> Result<Vec<String>, String> {
    let s = ModelSource::open(&source)?;
    let mut m = s.models();
    m.sort();
    if m.is_empty() {
        return Err("no models (.vmdl_c) in that file".into());
    }
    Ok(m)
}

#[derive(Serialize, Clone)]
struct ModelEditInfo {
    target: String,
    source: String,
    model: String,
    /// Files brought along (the model included) and their total size.
    files: usize,
    bytes: u64,
    /// Files the new model needs that nobody has: it may show pink or not at all for those.
    missing: Vec<String>,
}

/// An edit dropped because the file it was made on was swapped or the swap reverted.
#[derive(Serialize)]
struct Dropped {
    /// `voice`, `particle`, `model` (an older swap), `texture`, `material`, `graph`, `clip` or `physics`.
    kind: &'static str,
    path: String,
}

/// What `model_replace` did: the swap, and the edits made on the files it replaced.
#[derive(Serialize)]
struct ModelReplaced {
    #[serde(flatten)]
    info: ModelEditInfo,
    dropped: Vec<Dropped>,
}

/// Drops the pictures, graphs, clips, repairs and physics made on `paths`, the files a swap
/// brings or brought, and the voice and particle edits the new swap hides under `brings`.
/// Returns them in pack order.
fn drop_built_on(e: &mut Edits, paths: &std::collections::BTreeSet<String>, brings: &std::collections::BTreeSet<String>) -> Vec<Dropped> {
    fn take<T: Clone>(
        m: &mut Shared<std::collections::BTreeMap<String, T>>,
        paths: &std::collections::BTreeSet<String>,
        kind: &'static str,
        out: &mut Vec<Dropped>,
    ) {
        let hit: Vec<String> = m.keys().filter(|p| paths.contains(*p)).cloned().collect();
        for path in hit {
            m.remove(&path);
            out.push(Dropped { kind, path });
        }
    }
    let mut out = Vec::new();
    let voice: std::collections::BTreeSet<String> = e.voice_edits.keys().chain(e.voice_muted.iter()).filter(|p| brings.contains(*p)).cloned().collect();
    for path in voice {
        if e.voice_edits.contains_key(&path) {
            e.voice_edits.remove(&path);
        }
        if e.voice_muted.contains(&path) {
            e.voice_muted.remove(&path);
        }
        out.push(Dropped { kind: "voice", path });
    }
    take(&mut e.vfx_edits, brings, "particle", &mut out);
    // A material goes with its textures, whichever of them the swap touches; what another patch uses too stays.
    let hit = |p: &String, m: &MatEdit| paths.contains(p) || m.textures.iter().any(|t| paths.contains(t));
    let mats: Vec<String> = e.mat_edits.iter().filter(|(p, m)| hit(p, m)).map(|(p, _)| p.clone()).collect();
    let mut tex: std::collections::BTreeSet<String> = mats.iter().filter_map(|m| e.mat_edits.get(m)).flat_map(|m| m.textures.iter().cloned()).collect();
    tex.retain(|t| e.mat_edits.iter().all(|(p, m)| hit(p, m) || !m.textures.contains(t)));
    tex.extend(paths.iter().cloned());
    take(&mut e.tex_edits, &tex, "texture", &mut out);
    for path in mats {
        e.mat_edits.remove(&path);
        out.push(Dropped { kind: "material", path });
    }
    take(&mut e.anim_edits, paths, "graph", &mut out);
    // A clip goes with its soft, converted and placed entries.
    let clips: std::collections::BTreeSet<String> =
        e.clip_edits.keys().chain(e.soft_clips.iter()).chain(e.converted.keys()).chain(e.placed_clips.keys()).filter(|p| paths.contains(*p)).cloned().collect();
    for path in clips {
        if e.clip_edits.contains_key(&path) {
            e.clip_edits.remove(&path);
        }
        if e.soft_clips.contains(&path) {
            e.soft_clips.remove(&path);
        }
        if e.converted.contains_key(&path) {
            e.converted.remove(&path);
        }
        if e.placed_clips.contains_key(&path) {
            e.placed_clips.remove(&path);
        }
        out.push(Dropped { kind: "clip", path });
    }
    take(&mut e.phys_edits, paths, "physics", &mut out);
    out
}

/// Drops what a swap of `target` bringing `files` replaces. An older swap that brings other bytes for one of
/// them goes too; a file both bring byte for byte stays as it is, with the edits made on it.
fn clear_for_swap(e: &mut Edits, target: &str, files: &std::collections::BTreeMap<String, Blob>) -> Vec<Dropped> {
    let mut paths: std::collections::BTreeSet<String> = files.keys().cloned().collect();
    paths.insert(target.to_owned());
    if let Some(old) = e.model_edits.get(target) {
        paths.extend(old.files.keys().cloned());
    }
    let differs = |m: &ModelEdit| m.files.iter().any(|(p, b)| files.get(p).is_some_and(|new| new != b));
    let older: Vec<String> = e.model_edits.iter().filter(|(t, m)| t.as_str() != target && differs(m)).map(|(t, _)| t.clone()).collect();
    for t in &older {
        if let Some(m) = e.model_edits.remove(t) {
            paths.insert(t.clone());
            paths.extend(m.files.into_keys());
        }
    }
    keep_shared(e, Some(target), &mut paths);
    let brings = files.keys().filter(|p| paths.contains(*p)).cloned().collect();
    let mut dropped = drop_built_on(e, &paths, &brings);
    // Pack order: the swaps go after voice and particle edits.
    let at = dropped.iter().take_while(|d| matches!(d.kind, "voice" | "particle")).count();
    dropped.splice(at..at, older.into_iter().map(|path| Dropped { kind: "model", path }));
    dropped
}

/// Leaves out of `paths` what a swap other than that of `target` still brings: swaps that stay agree on the bytes.
fn keep_shared(e: &Edits, target: Option<&str>, paths: &mut std::collections::BTreeSet<String>) {
    for (_, m) in e.model_edits.iter().filter(|(t, _)| Some(t.as_str()) != target) {
        paths.retain(|p| !m.files.contains_key(p));
    }
}

/// Rebuilds the sound event files of the voice edits in `dropped`; `map` is asked for only when there are some.
fn resync_dropped(e: &mut Edits, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>, dropped: &[Dropped]) {
    let clips: Clips = dropped.iter().filter(|d| d.kind == "voice").map(|d| d.path.clone()).collect();
    if !clips.is_empty() {
        follow_voice_events(e, layers, &map(), &clips);
    }
}

/// The events map when there are voice edits a swap could drop: built before the store is locked.
fn map_for_drops(state: &AppState, layers: &Arc<Layers>) -> Option<Arc<EventsMap>> {
    (!state.edits().voice_edits.is_empty()).then(|| events_map(state, layers))
}

fn model_info(target: &str, e: &ModelEdit) -> ModelEditInfo {
    ModelEditInfo {
        target: target.to_string(),
        source: e.source.clone(),
        model: e.model.clone(),
        files: e.files.len(),
        bytes: e.files.values().map(|b| b.len() as u64).sum(),
        missing: e.missing.clone(),
    }
}

/// Put `model` from `source` (a VPK or a `.vmdl_c` file) in place of `target`, bringing every
/// mesh, material and texture it needs that the source has. Kept until packed, like the other
/// edits, and shown by the model viewer.
#[tauri::command(async)]
fn model_replace<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    target: String,
    source: String,
    model: Option<String>,
    state: State<AppState>,
) -> Result<ModelReplaced, String> {
    let of = state.mod_no();
    let vpk = open_archive(&state)?;
    if !target.ends_with(".vmdl_c") {
        return Err("only models (.vmdl_c) can be replaced here".into());
    }
    let src = ModelSource::open(&source)?;
    let models = src.models();
    let model = match model {
        Some(m) => m,
        None => {
            // One model, or the one with the same path, or the same file name.
            let name = target.rsplit('/').next().unwrap_or(&target);
            models
                .iter()
                .find(|m| m.eq_ignore_ascii_case(&target))
                .or_else(|| models.iter().find(|m| m.rsplit('/').next() == Some(name)))
                .or_else(|| if models.len() == 1 { models.first() } else { None })
                .cloned()
                .ok_or("that VPK has more than one model: pick which one")?
        }
    };
    let mut g = dl_vfx::model_swap::gather(&model, &target, |p| src.read(p))?;
    // Engine-wide default textures some builds ship: replacing them would change every
    // material in the game that falls back to them, so keep the game's own.
    let defaults = dl_data::newest().paths.materials.defaults.as_str();
    g.files.retain(|p, _| !(p.starts_with(defaults) && vpk.contains(p)));
    // A file missing from the source is fine when the opened mod or the game has it.
    let missing: Vec<String> = g.missing.into_iter().filter(|p| !vpk.contains(p)).collect();
    let edit = ModelEdit { source: source.clone(), model, files: g.files.into_iter().map(|(p, b)| (p, Blob::from(b))).collect(), missing };
    let info = model_info(&target, &edit);
    // What was made on the old model or on the files this swap brings does not fit it.
    let map = map_for_drops(&state, &vpk);
    let dropped = change(&state, of, |e| {
        let dropped = clear_for_swap(e, &target, &edit.files);
        resync_dropped(e, &vpk, || map.unwrap_or_else(|| events_map(&state, &vpk)), &dropped);
        e.model_edits.insert(target, edit);
        Ok(dropped)
    })?;
    state.preview_cache.lock().unwrap().clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(ModelReplaced { info, dropped })
}

#[tauri::command]
fn model_edits(state: State<AppState>) -> Vec<ModelEditInfo> {
    state.edits().model_edits.iter().map(|(t, e)| model_info(t, e)).collect()
}

/// Undo model replacements (`None` = all of them), with the edits made on the files they
/// brought. Returns those edits.
#[tauri::command(async)]
fn model_revert<R: tauri::Runtime>(app: tauri::AppHandle<R>, targets: Option<Vec<String>>, state: State<AppState>) -> Result<Vec<Dropped>, String> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    let map = layers.as_ref().and_then(|l| map_for_drops(&state, l));
    let dropped = change(&state, of, |e| {
        let gone: Vec<(String, ModelEdit)> = match targets {
            Some(t) => t.into_iter().filter_map(|x| e.model_edits.remove(&x).map(|e| (x, e))).collect(),
            None => std::mem::take(&mut e.model_edits).iter().map(|(t, e)| (t.clone(), e.clone())).collect(),
        };
        let mut paths = gone.iter().flat_map(|(t, e)| std::iter::once(t.clone()).chain(e.files.keys().cloned())).collect();
        keep_shared(e, None, &mut paths);
        let dropped = drop_built_on(e, &paths, &Default::default());
        if let Some(layers) = &layers {
            resync_dropped(e, layers, || map.unwrap_or_else(|| events_map(&state, layers)), &dropped);
        }
        Ok(dropped)
    })?;
    state.preview_cache.lock().unwrap().clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(dropped)
}

type Signature = Vec<(u64, std::time::SystemTime)>;

/// Size and change time of a VPK set (the dir file and its numbered archives).
fn vpk_signature(dir: &std::path::Path) -> Option<Signature> {
    let mut out = Vec::new();
    let m = std::fs::metadata(dir).ok()?;
    out.push((m.len(), m.modified().ok()?));
    let name = dir.file_name()?.to_string_lossy().to_string();
    if let Some(stem) = name.strip_suffix("_dir.vpk") {
        for i in 0..1000 {
            let p = dir.with_file_name(format!("{stem}_{i:03}.vpk"));
            match std::fs::metadata(&p) {
                Ok(m) => out.push((m.len(), m.modified().ok()?)),
                Err(_) => break,
            }
        }
    }
    Some(out)
}

/// Reads the opened mod again from `path`, under its edits. False when another mod was opened meanwhile.
fn read_opened_again(state: &AppState, cur: &Arc<Layers>, path: &std::path::Path) -> Result<bool, String> {
    let top = VpkArchive::open(path).map_err(|e| e.to_string())?;
    let base = cur.base().and_then(|b| VpkArchive::open(b.dir_path()).ok());
    {
        let mut g = held(&state.vpk);
        if !g.as_ref().is_some_and(|x| Arc::ptr_eq(x, cur)) {
            return Ok(false);
        }
        *g = Some(Arc::new(Layers::new(top, base)));
        *held(&state.replaced) = None;
    }
    archive_changed(state);
    held(&state.preview_cache).clear();
    Ok(true)
}

/// The opened VPK on disk as the watcher last saw it.
#[derive(Default)]
struct Watch {
    last: Option<(std::path::PathBuf, Signature)>,
    pending: Option<Signature>,
}

impl Watch {
    /// One look at the opened file: when another program rewrote it, reads it again and returns its path.
    fn look(&mut self, state: &AppState) -> Option<std::path::PathBuf> {
        let Some(cur) = held(&state.vpk).clone() else {
            self.last = None;
            return None;
        };
        let path = backups::opened_path(state, &cur);
        let sig = vpk_signature(&path)?;
        match &self.last {
            Some((p, s)) if *p == path && *s == sig => return None,
            Some((p, _)) if *p == path => {}
            _ => {
                self.last = Some((path, sig));
                self.pending = None;
                return None;
            }
        }
        // Changed: wait until the writer is done (same signature twice in a row).
        if self.pending.as_ref() != Some(&sig) {
            self.pending = Some(sig);
            return None;
        }
        self.pending = None;
        // Our own pack of this mod: what is shown is the same.
        if held(&state.packed).iter().any(|(p, w)| w.mine && w.stamp == stamp(&path) && is_same_file(p, &path)) {
            self.last = Some((path, sig));
            return None;
        }
        // Turned off or packed since: the next look.
        let _one = held(&state.files);
        if backups::opened_path(state, &cur) != path || vpk_signature(&path).as_ref() != Some(&sig) {
            return None;
        }
        // Half-written: the next look.
        let read = read_opened_again(state, &cur, &path).ok()?;
        self.last = read.then(|| (path.clone(), sig));
        read.then_some(path)
    }
}

/// Watch the opened VPK on disk and tell the windows when it was read again (the model viewer reloads itself).
fn watch_opened_vpk<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    let mut watch = Watch::default();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(800));
        if let Some(path) = watch.look(&app.state::<AppState>()) {
            let _ = app.emit("vpk-changed", path.to_string_lossy().to_string());
            let _ = app.emit_to("viewer", "textures-changed", ());
        }
    }
}

/// The page has changes it has not applied yet, or no longer has.
#[tauri::command]
fn page_pending(on: bool, state: State<AppState>) {
    state.page_pending.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Closing the main window now would lose work.
fn has_unsaved(state: &AppState) -> bool {
    held(&state.history.steps).dirty() || state.page_pending.load(std::sync::atomic::Ordering::Relaxed)
}

/// The page asked what to do with the changes: end the app.
#[tauri::command]
fn quit<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    app.exit(0);
}

/// The app as it runs: plugins, state, watcher, every command and the window rules.
fn app<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            let h = app.handle().clone();
            std::thread::spawn(move || watch_opened_vpk(h));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cache::cache_info,
            cache::cache_start,
            cache::cache_stop,
            cache::cache_delete,
            cache::cache_folder,
            cache::cache_model_next,
            cache::cache_model_put,
            cache::model_thumb_kept,
            physics::phys_read,
            physics::phys_preview,
            physics::phys_bones,
            physics::phys_models,
            physics::phys_apply,
            physics::phys_revert,
            physics::phys_edits,
            vfx_heat,
            physics::phys_clips,
            physics::phys_clip_glb,
            library_scan,
            library_toggle,
            library_put_together,
            start_game,
            open_vpk,
            set_game_vpk,
            search_vpk,
            list_dir,
            extract_entries,
            preview_texture,
            model_open,
            model_glb,
            model_clip_glb,
            open_viewer_window,
            viewer_target,
            voice_open,
            voice_set_scope,
            voice_search,
            voice_audio,
            voice_replace,
            voice_revert,
            voice_edits,
            voice_mute_clips,
            voice_mute_matching,
            voice_tree,
            voice_revert_matching,
            voice_replace_spread,
            voice_stage_file,
            voice_save_clip,
            pack_vpk,
            vfx_scan,
            vfx_list,
            vfx_raw,
            vfx_data,
            vfx_apply,
            vfx_edits,
            vfx_hide,
            export_dmm,
            open_kofi,
            model_preview,
            model_preview_glb,
            vpk_overview,
            extra::extractor_preview,
            extra::extractor_glb,
            extra::extractor_image,
            library_export,
            vfx_revert,
            effect_copy::ability_effect_own,
            ability_data::ability_effect_set,
            ability_data::ability_previews,
            effect_names::pack_unplayed,
            texture_alpha,
            texture_image,
            texture_edits,
            texture_cards,
            texture_revert,
            anim_heroes,
            anim_graphs,
            anim_graph,
            anim_clips,
            anim_soften,
            anim_loop,
            anim_swap,
            anim_revert,
            viewer_take_clip,
            model_prepare,
            game_addons,
            test_in_game,
            backups::backup_restore,
            backups::backups_free,
            model_opening_glb,
            model_sources,
            model_replace,
            model_edits,
            model_revert,
            extra::edit_state,
            extra::undo_checkpoint,
            extra::undo_discard,
            extra::undo,
            extra::edits_save,
            extra::edits_start_here,
            extra::aside_bring_back,
            extra::edits_load,
            extra::sounds_list,
            extra::sounds_mkdir,
            extra::sounds_import,
            extra::sounds_add,
            extra::sounds_delete,
            extra::sounds_move,
            extra::sounds_rename,
            extra::sounds_read,
            extra::hero_names,
            select::select_heroes,
            select::select_text,
            select::hero_title_set,
            select::hero_name_set,
            select::title_fonts,
            select::title_draw,
            select::svg_read,
            extra::image_list,
            extra::extractor_open,
            extra::extractor_models,
            extra::extractor_export,
            packing::image_png,
            packing::image_save,
            packing::images_save,
            packing::extract_vpk,
            packing::extract_folder,
            packing::edited_paths,
            packing::library_extract,
            packing::library_vpk,
            packing::library_reveal,
            packing::open_link,
            packing::extractor_vpk,
            packing::model_thumb_glb,
            packing::dir_samples,
            extra::redo,
            effect::effect_list,
            effect::effect_open,
            effect::effect_open_together,
            effect::effect_open_still,
            effect::effect_tree,
            effect::effect_index,
            effect::effect_abilities,
            effect::effect_stop,
            effect::effect_frames,
            effect::effect_change,
            effect::effect_texture,
            effect::effect_model,
            effect::effect_close,
            effect_edit::effect_edit_open,
            effect_edit::effect_edit_fields,
            effect_edit::effect_edit_apply,
            effect_edit::effect_edit_revert,
            effect_edit::effect_edit_replay,
            effect_edit::effect_edit_new_parts,
            effect_edit::effect_edit_part_fields,
            effect_edit::effect_edit_part,
            effect_edit::effect_edit_place_ops,
            effect_edit::effect_edit_plain_textures,
            effect_copy::effect_edit_own,
            effect_copy::effect_edit_duplicate,
            effect_copy::effect_edit_borrow,
            page_pending,
            quit
        ])
        .on_window_event(|window, event| {
            // Closing the viewer only hides it: the next model opens without a new window.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "viewer" {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                // The page asks first, then calls `quit`.
                if window.label() == "main" && has_unsaved(&window.state::<AppState>()) {
                    api.prevent_close();
                    let _ = window.emit_to("main", "close-asked", ());
                    return;
                }
            }
            if let tauri::WindowEvent::Destroyed = event {
                match window.label() {
                    // Closing the viewer frees the open model.
                    "viewer" => {
                        let state = window.state::<AppState>();
                        *state.session.lock().unwrap() = None;
                        *state.viewer_target.lock().unwrap() = None;
                    }
                    // Closing the main window quits, even if the viewer is still open.
                    "main" => window.app_handle().exit(0),
                    _ => {}
                }
            }
        })
}

fn main() {
    let context = tauri::generate_context!();
    // Before the window makes its folder.
    backups::begin(std::path::Path::new(""), extra::never_ran(&context.config().identifier));
    modzip::clean_up();
    app(tauri::Builder::default()).run(context).expect("error while running Deadforge");
}

#[cfg(test)]
mod zip_tests {
    #[test]
    fn a_clip_that_only_adds_is_not_placed_as_a_pose() {
        let menu = format!("models/{}.vnmgraph", dl_data::newest().paths.animation.menu_graph);
        let game = "models/heroes/x/x.vnmgraph";
        let own: Option<&[u8]> = Some(b"not a clip");
        for embedded in [true, false] {
            assert!(super::slot_copy(&menu, own, "a/b_add.vnmclip_c", true, embedded).unwrap_err().starts_with("\"b_add\" only adds"));
            assert_eq!(super::slot_copy(game, own, "b", true, embedded), Ok(false));
            assert_eq!(super::slot_copy(&menu, own, "b", false, embedded), Ok(true));
        }
        assert_eq!(super::slot_copy(game, own, "b", false, true), Ok(true));
        assert_eq!(super::slot_copy(game, own, "b", false, false), Ok(false));
    }

    #[test]
    fn stored_zip_writes() {
        let p = std::env::temp_dir().join("df_zip_test.zip");
        super::write_stored_zip(&p, &[("pak01_dir.vpk".into(), b"hello vpk".to_vec())]).unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() > 9);
    }

    #[test]
    fn a_zip_that_cannot_be_written_leaves_the_old_one() {
        let d = std::env::temp_dir().join(format!("df-zip-{}", std::process::id()));
        // The new file cannot be made: a folder holds its name.
        std::fs::create_dir_all(d.join("mod.zip.writing")).unwrap();
        let p = d.join("mod.zip");
        std::fs::write(&p, b"the old zip").unwrap();
        let files = [("pak01_dir.vpk".into(), b"hello vpk".to_vec())];
        assert!(super::write_stored_zip(&p, &files).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"the old zip");
        std::fs::remove_dir(d.join("mod.zip.writing")).unwrap();
        super::write_stored_zip(&p, &files).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        assert_ne!(std::fs::read(&p).unwrap(), b"the old zip");
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod material_tests {
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};

    // A compiled material naming these textures.
    fn material(params: &[(&str, &str)]) -> Vec<u8> {
        let p = |(n, t): &(&str, &str)| Value::Object(vec![("m_name".into(), Value::String((*n).into())), ("m_pValue".into(), Value::String((*t).into()))]);
        let v = Value::Object(vec![("m_textureParams".into(), Value::Array(params.iter().map(p).collect()))]);
        let header = Header { version: Version::V4, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut buf = s2_resource::ResourceBuf::new(0);
        buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V4).unwrap()).encode().unwrap()).unwrap();
        buf.encode()
    }

    #[test]
    fn materials_name_their_textures() {
        let m = material(&[("g_tNormal", "materials/n.vtex"), ("g_tColor", "materials/c.vtex"), ("g_tNprOutlineMask", "materials/o.vtex")]);
        assert_eq!(super::material_color_texture(&m).as_deref(), Some("materials/c.vtex_c"));
        assert_eq!(super::material_picture_textures(&m), ["materials/c.vtex_c"]);
        assert_eq!(super::material_json(&m).and_then(|v| v["m_textureParams"].as_array().map(|a| a.len())), Some(3));
    }
}

#[cfg(test)]
mod seam_tests {
    #[test]
    #[should_panic(expected = "run it in a Sandbox")]
    fn a_test_cannot_reach_the_creators_own_folder() {
        super::seams::in_a_sandbox(std::path::Path::new("C:/creator/AppData/Roaming/Deadforge"));
    }

    #[test]
    fn the_spread_seed_is_the_clock_unless_a_recording_fixes_it() {
        assert!(super::spread_seed() > 1_700_000_000_000_000_000);
        *super::seams::SPREAD_SEED.lock().unwrap() = Some(7);
        assert_eq!(super::spread_seed(), 7);
        *super::seams::SPREAD_SEED.lock().unwrap() = None;
        assert!(super::spread_seed() > 1_700_000_000_000_000_000);
    }

    #[test]
    fn test_in_game_uses_the_recording_folder_only_when_one_is_set() {
        let _alone = super::held(&super::seams::ALONE);
        let d = std::env::temp_dir().join(format!("df-addons-seam-{}", std::process::id()));
        std::fs::create_dir_all(d.join("addons")).unwrap();
        let mod_vpk = d.join("addons").join("pak01_dir.vpk");
        s2_vpk::write_vpk(&mod_vpk, &[("a.txt".to_string(), b"a".to_vec())]).unwrap();
        let layers = s2_vpk::Layers::new(s2_vpk::VpkArchive::open(&mod_vpk).unwrap(), None);
        assert_eq!(super::addons_dir(&layers), Some(d.join("addons")));
        *super::seams::ADDONS.lock().unwrap() = Some(d.join("elsewhere"));
        assert_eq!(super::addons_dir(&layers), Some(d.join("elsewhere")));
        *super::seams::ADDONS.lock().unwrap() = None;
        assert_eq!(super::addons_dir(&layers), Some(d.join("addons")));
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod gameinfo_tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    const GAMEINFO: &str = "\"GameInfo\"\r\n{\r\n\tFileSystem\r\n\t{\r\n\t\tSearchPaths\r\n\t\t{\r\n\t\t\tGame_LowViolence\tcitadel_lv\r\n\t\t\tGame\t\t\t\tCitadel/Addons\r\n\t\t\tGame\t\t\t\tcitadel\r\n\t\t}\r\n\t}\r\n}\r\n";

    /// A fake install with these gameinfo files: does it read its addons folder?
    fn mounts(gameinfo: &str, branch: Option<&str>) -> bool {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("df-gameinfo-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let citadel = root.join("game").join("citadel");
        std::fs::create_dir_all(citadel.join("addons")).unwrap();
        std::fs::write(citadel.join("pak01_dir.vpk"), b"x").unwrap();
        std::fs::write(citadel.join("gameinfo.gi"), gameinfo).unwrap();
        if let Some(b) = branch {
            std::fs::write(citadel.join("gameinfo_branchspecific.gi"), b).unwrap();
        }
        let got = super::reads_addons(&citadel.join("addons"));
        let _ = std::fs::remove_dir_all(&root);
        got
    }

    #[test]
    fn the_addons_path_is_a_game_search_path() {
        assert!(mounts(GAMEINFO, None));
        let off = [
            GAMEINFO.replace("\t\t\tGame\t\t\t\tCitadel/Addons", "\t\t\t// Game\t\t\t\tcitadel/addons"),
            GAMEINFO.replace("Citadel/Addons", "citadel/addons_old"),
            GAMEINFO.replace("Game\t\t\t\tCitadel", "Write\t\t\t\tCitadel"),
            GAMEINFO.replace("\t\tSearchPaths", "\t\t// paths\\\n\t\tSearchPaths"),
        ];
        for gi in off {
            assert!(!mounts(&gi, None), "{gi}");
        }
        assert!(!mounts("\"GameInfo\" {", None));
    }

    #[test]
    fn the_addons_path_is_mounted_as_the_engine_reads_gameinfo() {
        let on = [GAMEINFO.replace("Citadel/Addons", "citadel\\addons"), GAMEINFO.replace("Citadel/Addons", "./citadel//addons/")];
        for gi in on {
            assert!(mounts(&gi, None), "{gi}");
        }
        let off = GAMEINFO.replace("Citadel/Addons", "citadel/addons [$LINUX]");
        assert!(!mounts(&off, None), "{off}");
        let branch = "\"GameInfo\" { FileSystem { SearchPaths { Game citadel } } }";
        assert!(!mounts(GAMEINFO, Some(branch)), "the branch file's search paths replace the main ones");
    }

    #[test]
    fn addon_paks_are_listed_in_the_order_the_game_searches_them() {
        let mut paks: Vec<super::AddonPak> =
            ["pak10_dir.vpk", "PAK05_dir.vpk", "pak04_dir.vpk"].map(|n| super::AddonPak { name: n.into(), bytes: 0, mine: false }).into_iter().collect();
        super::in_search_order(&mut paks);
        assert_eq!(paks.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["pak04_dir.vpk", "PAK05_dir.vpk", "pak10_dir.vpk"]);
    }

    #[test]
    fn a_mod_manager_zip_holds_a_pak_the_game_mounts() {
        assert_eq!(super::dmm_pak_name(Some("pak42_dir.vpk".into())).unwrap(), "pak42_dir.vpk");
        assert_eq!(super::dmm_pak_name(None).unwrap(), "pak01_dir.vpk");
        for bad in ["pak00_dir.vpk", "pak123_dir.vpk", "pakxx_dir.vpk"] {
            assert!(super::dmm_pak_name(Some(bad.into())).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_library_zip_is_only_made_of_a_pak_the_game_mounts() {
        let dir = std::env::temp_dir().join(format!("deadforge-libzip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["mod_dir.vpk", "pak00_dir.vpk"] {
            std::fs::write(dir.join(n), b"x").unwrap();
            let out = dir.join("out.zip");
            let r = super::library_export(dir.display().to_string(), n.into(), out.display().to_string());
            assert!(r.is_err(), "{n}: {r:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_paks_the_engine_mounts_are_addons() {
        for good in ["pak01_dir.vpk", "PAK99_DIR.VPK"] {
            assert!(super::is_pak_name(good), "{good}");
        }
        for bad in ["pak00_dir.vpk", "pak1_dir.vpk", "pak001_dir.vpk", "pak01_000.vpk", "pak0a_dir.vpk"] {
            assert!(!super::is_pak_name(bad), "{bad}");
        }
    }
}

#[cfg(test)]
mod store_tests {
    use super::{
        clear_for_swap, drop_built_on, follow_voice_events, load_saved, material_patch, opaque_users_refusal, physics::PhysEdit, resync_dropped,
        revert_textures, store_patch, sync_voice_events, view_of, AnimEdit, Blob, Edits, EventsMap, Kind, Layers, MatEdit, ModelEdit, TexEdit, VfxEdit,
        VpkArchive,
    };
    use dl_voice::testdata::{clip, events};
    use s2_kv3::Value;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const EVENTS: &str = "soundevents/vo/hero_a.vsndevts_c";
    const A: &str = "sounds/vo/a/a_01.vsnd_c";
    const B: &str = "sounds/vo/a/b_01.vsnd_c";

    /// An events file with a line for `A` (1 s) and one for `B` (2 s).
    fn hero_events() -> Vec<u8> {
        hero_events_with(2.0)
    }

    fn hero_events_with(b: f64) -> Vec<u8> {
        let line =
            |clip: &str, secs: f64| Value::Object(vec![("vsnd_files".into(), Value::String(clip.into())), ("vsnd_duration".into(), Value::Double(secs))]);
        events(vec![("a_line", line("sounds/vo/a/a_01.vsnd", 1.0)), ("b_line", line("sounds/vo/a/b_01.vsnd", b))])
    }

    struct Game(std::path::PathBuf);

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A game holding `extra` besides the clips `A` and `B`.
    fn game_with(tag: &str, extra: Vec<(String, Vec<u8>)>) -> (Game, Arc<Layers>) {
        let dir = Game(std::env::temp_dir().join(format!("df-voice-events-{}-{tag}", std::process::id())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let vpk = dir.0.join("pak01_dir.vpk");
        let mut files = vec![(A.to_string(), clip(1, 44100, -1)), (B.to_string(), clip(1, 88200, -1))];
        files.extend(extra);
        s2_vpk::write_vpk(&vpk, &files).unwrap();
        let layers = Arc::new(Layers::new(VpkArchive::open(&vpk).unwrap(), None));
        (dir, layers)
    }

    /// A game holding `stored` as the events file and the clips `A` and `B`, and its events map.
    fn voice_game(tag: &str, stored: &[u8]) -> (Game, Arc<Layers>, EventsMap) {
        let (dir, layers) = game_with(tag, vec![(EVENTS.to_string(), stored.to_vec())]);
        let map = EventsMap::build(&layers);
        (dir, layers, map)
    }

    fn durations(file: &[u8]) -> Vec<(String, Option<f64>)> {
        dl_voice::lines_from_soundevents(file, EVENTS).into_iter().map(|l| (l.event, l.duration)).collect()
    }

    fn tex() -> TexEdit {
        TexEdit::new(Blob::from_static(b"t"), 0.0)
    }

    fn phys() -> PhysEdit {
        PhysEdit { bytes: Blob::from_static(b"p"), settings: Default::default(), skipped: 0 }
    }

    #[test]
    fn physics_that_no_longer_tunes_is_dropped_with_a_note() {
        let (_dir, layers) = game_with("retune", vec![("models/x.vmdl_c".into(), b"not a model".to_vec())]);
        let state = super::AppState::default();
        *super::held(&state.vpk) = Some(layers);
        let settings = serde_json::from_value(serde_json::json!({ "added": [{ "bones": ["a", "b"] }] })).unwrap();
        super::held(&state.store).phys_edits.insert("models/x.vmdl_c".into(), PhysEdit { bytes: Blob::from_static(b"p"), settings, skipped: 0 });
        let notes = super::retune_physics(&state, 0, &["models/x.vmdl_c".into()]);
        assert!(state.edits().phys_edits.is_empty());
        assert!(notes.len() == 1 && notes[0].contains("models/x.vmdl_c"), "{notes:?}");
        // A model that cannot be read says nothing about the settings, so they stay.
        let settings = serde_json::from_value(serde_json::json!({ "loose": 1.0 })).unwrap();
        super::held(&state.store).phys_edits.insert("models/gone.vmdl_c".into(), PhysEdit { bytes: Blob::from_static(b"p"), settings, skipped: 0 });
        let notes = super::retune_physics(&state, 0, &["models/gone.vmdl_c".into()]);
        assert!(state.edits().phys_edits.contains_key("models/gone.vmdl_c"));
        assert!(notes.len() == 1 && notes[0].contains("not tuned again"), "{notes:?}");
    }

    #[test]
    fn a_long_list_of_names_is_cut() {
        assert_eq!(super::some_of(&["a"]), "a");
        assert_eq!(super::some_of(&["a", "b", "c"]), "a, b, c");
        assert_eq!(super::some_of(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    }

    #[test]
    fn a_model_whose_building_panics_is_not_waited_for() {
        let all = std::sync::Mutex::new(std::collections::BTreeSet::new());
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _b = super::Building::start(&all, "m/a.vmdl_c").unwrap();
            assert!(super::Building::start(&all, "m/a.vmdl_c").is_none(), "one at a time");
            panic!("a broken model");
        }));
        assert!(r.is_err() && super::held(&all).is_empty());
    }

    #[test]
    fn edits_built_on_a_swapped_file_go_with_it() {
        let mut e = Edits::default();
        e.tex_edits.insert("m/a.vtex_c".into(), tex());
        e.tex_edits.insert("m/b.vtex_c".into(), tex());
        e.clip_edits.insert("m/x.vmdl_c".into(), Blob::from_static(b"c"));
        e.clip_edits.insert("m/c.vnmclip_c".into(), Blob::from_static(b"c"));
        e.phys_edits.insert("m/x.vmdl_c".into(), phys());
        e.phys_edits.insert("m/y.vmdl_c".into(), phys());
        let kept = e.clone();
        let paths = ["m/a.vtex_c", "m/x.vmdl_c"].map(String::from).into();
        let dropped = drop_built_on(&mut e, &paths, &Default::default());
        let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
        assert_eq!(gone, [("texture", "m/a.vtex_c"), ("clip", "m/x.vmdl_c"), ("physics", "m/x.vmdl_c")]);
        assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c"]);
        assert_eq!(e.clip_edits.keys().collect::<Vec<_>>(), ["m/c.vnmclip_c"]);
        assert_eq!(e.phys_edits.keys().collect::<Vec<_>>(), ["m/y.vmdl_c"]);
        assert_eq!((kept.tex_edits.len(), kept.clip_edits.len(), kept.phys_edits.len()), (2, 2, 2));
    }

    #[test]
    fn slots_with_clips_of_one_name_get_their_own_copies() {
        let copy = |slot: &str| super::placed_copy_name(slot, "m/clips/wave.vnmclip");
        assert_eq!(copy("m/clips/idle.vnmclip"), "m/clips/wave__at_idle.vnmclip");
        assert_eq!(copy("m/dmx/animation/idle.vnmclip"), "m/clips/wave__at_animation_idle.vnmclip");
    }

    #[test]
    fn graphs_and_clip_entries_on_a_swapped_file_go_with_it() {
        let mut e = Edits::default();
        let graph = || AnimEdit { swaps: Default::default(), loops: Default::default(), bytes: Blob::from_static(b"g") };
        e.anim_edits.insert("m/g.vnmgraph_c".into(), graph());
        e.anim_edits.insert("m/h.vnmgraph_c".into(), graph());
        for c in ["m/c.vnmclip_c", "m/d.vnmclip_c"] {
            e.clip_edits.insert(c.into(), Blob::from_static(b"c"));
            e.soft_clips.insert(c.into());
            e.converted.insert(c.into(), "slot".into());
        }
        e.placed_clips.insert("m/c.vnmclip_c".into(), ("a".into(), "b".into(), "skel".into()));
        e.placed_clips.insert("m/p.vnmclip_c".into(), ("a".into(), "b".into(), "skel".into()));
        let paths = ["m/g.vnmgraph_c", "m/c.vnmclip_c", "m/p.vnmclip_c"].map(String::from).into();
        let dropped = drop_built_on(&mut e, &paths, &Default::default());
        let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
        assert_eq!(gone, [("graph", "m/g.vnmgraph_c"), ("clip", "m/c.vnmclip_c"), ("clip", "m/p.vnmclip_c")]);
        assert_eq!(e.anim_edits.keys().collect::<Vec<_>>(), ["m/h.vnmgraph_c"]);
        assert_eq!(e.clip_edits.keys().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
        assert_eq!(e.soft_clips.iter().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
        assert_eq!(e.converted.keys().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
        assert!(e.placed_clips.is_empty());
    }

    #[test]
    fn voice_and_particles_go_where_the_new_swap_brings_a_file() {
        let mut e = Edits::default();
        e.voice_edits.insert("s/a.vsnd_c".into(), Blob::from_static(b"v"));
        e.voice_edits.insert("s/c.vsnd_c".into(), Blob::from_static(b"v"));
        e.voice_muted.insert("s/a.vsnd_c".into());
        e.voice_muted.insert("s/b.vsnd_c".into());
        e.vfx_edits.insert("p/a.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"f"), changed: 1, skipped: 0, look: Default::default(), own: None });
        e.vfx_edits.insert("p/b.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"f"), changed: 1, skipped: 0, look: Default::default(), own: None });
        let paths: std::collections::BTreeSet<String> = ["s/a.vsnd_c", "s/b.vsnd_c", "p/a.vpcf_c"].map(String::from).into();
        // A revert unhides them.
        let kept = e.clone();
        assert!(drop_built_on(&mut e, &paths, &Default::default()).is_empty());
        assert!(e.same_as(&kept));
        let dropped = drop_built_on(&mut e, &paths, &paths);
        let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
        assert_eq!(gone, [("voice", "s/a.vsnd_c"), ("voice", "s/b.vsnd_c"), ("particle", "p/a.vpcf_c")]);
        assert_eq!(e.voice_edits.keys().collect::<Vec<_>>(), ["s/c.vsnd_c"]);
        assert!(e.voice_muted.is_empty());
        assert_eq!(e.vfx_edits.keys().collect::<Vec<_>>(), ["p/b.vpcf_c"]);
    }

    fn files(bytes: &'static [u8], paths: &[&str]) -> BTreeMap<String, Blob> {
        paths.iter().map(|f| (f.to_string(), Blob::from_static(bytes))).collect()
    }

    fn swap(paths: &[&str]) -> ModelEdit {
        ModelEdit { source: "s.vpk".into(), model: "m".into(), files: files(b"m", paths), missing: vec![] }
    }

    #[test]
    fn a_swap_bringing_a_file_of_an_older_swap_drops_it_and_undo_brings_it_back() {
        let mut e = Edits::default();
        e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/shared.vtex_c", "m/a.vtex_c"]));
        e.model_edits.insert("m/c.vmdl_c".into(), swap(&["m/c.vmdl_c", "m/c.vtex_c"]));
        e.tex_edits.insert("m/a.vtex_c".into(), tex());
        e.tex_edits.insert("m/c.vtex_c".into(), tex());
        let mut history = dl_workspace::History::new(30);
        history.checkpoint("replace model".into(), e.clone());
        let dropped = clear_for_swap(&mut e, "m/b.vmdl_c", &files(b"other", &["m/b.vmdl_c", "m/shared.vtex_c"]));
        e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/shared.vtex_c"]));
        let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
        assert_eq!(gone, [("model", "m/a.vmdl_c"), ("texture", "m/a.vtex_c")]);
        assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/b.vmdl_c", "m/c.vmdl_c"]);
        assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/c.vtex_c"]);
        let after = e.clone();
        let (_, back) = history.undo(e).unwrap();
        assert_eq!(back.model_edits.keys().collect::<Vec<_>>(), ["m/a.vmdl_c", "m/c.vmdl_c"]);
        assert_eq!(back.tex_edits.keys().collect::<Vec<_>>(), ["m/a.vtex_c", "m/c.vtex_c"]);
        let (_, again) = history.redo(back).unwrap();
        assert!(again.same_as(&after));
    }

    #[test]
    fn swaps_that_share_no_file_stay() {
        let mut e = Edits::default();
        e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/a.vtex_c"]));
        e.tex_edits.insert("m/a.vtex_c".into(), tex());
        let kept = e.clone();
        assert!(clear_for_swap(&mut e, "m/b.vmdl_c", &files(b"other", &["m/b.vmdl_c", "m/b.vtex_c"])).is_empty());
        assert!(e.same_as(&kept));
    }

    fn gone(dropped: &[super::Dropped]) -> Vec<(&str, &str)> {
        dropped.iter().map(|d| (d.kind, d.path.as_str())).collect()
    }

    #[test]
    fn swaps_that_share_a_file_byte_for_byte_stay_with_the_edits_on_it() {
        let mut e = Edits::default();
        e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/shared.vtex_c", "m/a.vtex_c"]));
        for t in ["m/shared.vtex_c", "m/a.vtex_c", "m/b.vtex_c"] {
            e.tex_edits.insert(t.into(), tex());
        }
        let new = files(b"m", &["m/b.vmdl_c", "m/shared.vtex_c", "m/b.vtex_c"]);
        assert_eq!(gone(&clear_for_swap(&mut e, "m/b.vmdl_c", &new)), [("texture", "m/b.vtex_c")]);
        e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/shared.vtex_c", "m/b.vtex_c"]));
        assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/a.vtex_c", "m/shared.vtex_c"]);
        // Another model for the same target: the other swap still brings the shared file.
        let again = files(b"new", &["m/b.vmdl_c", "m/new.vtex_c"]);
        assert!(clear_for_swap(&mut e, "m/b.vmdl_c", &again).is_empty());
        assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/a.vmdl_c", "m/b.vmdl_c"]);
        assert!(e.tex_edits.contains_key("m/shared.vtex_c"));
    }

    #[test]
    fn a_swap_drops_every_older_swap_it_disagrees_with_and_every_kind_in_pack_order() {
        let mut e = Edits::default();
        e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/one.vtex_c"]));
        e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/two.vtex_c"]));
        e.model_edits.insert("m/c.vmdl_c".into(), swap(&["m/c.vmdl_c", "m/same.vtex_c"]));
        e.voice_edits.insert("s/v.vsnd_c".into(), Blob::from_static(b"v"));
        e.vfx_edits.insert("p/e.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"p"), changed: 1, skipped: 0, look: Default::default(), own: None });
        e.tex_edits.insert("m/one.vtex_c".into(), tex());
        e.phys_edits.insert("m/b.vmdl_c".into(), phys());
        let mut new = files(b"other", &["m/d.vmdl_c", "m/one.vtex_c", "m/two.vtex_c", "s/v.vsnd_c", "p/e.vpcf_c"]);
        new.extend(files(b"m", &["m/same.vtex_c"]));
        let want = [
            ("voice", "s/v.vsnd_c"),
            ("particle", "p/e.vpcf_c"),
            ("model", "m/a.vmdl_c"),
            ("model", "m/b.vmdl_c"),
            ("texture", "m/one.vtex_c"),
            ("physics", "m/b.vmdl_c"),
        ];
        assert_eq!(gone(&clear_for_swap(&mut e, "m/d.vmdl_c", &new)), want);
        assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/c.vmdl_c"]);
    }

    fn mat(textures: &[&str]) -> MatEdit {
        MatEdit { bytes: Blob::from_static(b"m"), textures: textures.iter().map(|t| t.to_string()).collect() }
    }

    #[test]
    fn a_material_edit_goes_with_its_textures() {
        let mut e = Edits::default();
        for t in ["m/a.vtex_c", "m/a_metal.vtex_c", "m/b.vtex_c", "m/c.vtex_c"] {
            e.tex_edits.insert(t.into(), tex());
        }
        e.mat_edits.insert("m/a.vmat_c".into(), mat(&["m/a.vtex_c", "m/a_metal.vtex_c"]));
        e.mat_edits.insert("m/c.vmat_c".into(), mat(&["m/c.vtex_c"]));
        // The swap brings the material: the patch goes whole, textures first.
        let dropped = drop_built_on(&mut e.clone(), &["m/a.vmat_c".to_string()].into(), &Default::default());
        let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
        assert_eq!(gone, [("texture", "m/a.vtex_c"), ("texture", "m/a_metal.vtex_c"), ("material", "m/a.vmat_c")]);
        // It brings one of its textures: the same.
        let dropped = drop_built_on(&mut e, &["m/a_metal.vtex_c".to_string()].into(), &Default::default());
        assert_eq!(dropped.len(), 3);
        assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c", "m/c.vtex_c"]);
        assert_eq!(e.mat_edits.keys().collect::<Vec<_>>(), ["m/c.vmat_c"]);
        // Reverting one texture of a patch reverts all of it.
        revert_textures(&mut e, Some(&["m/c.vtex_c".to_string()]), None);
        assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c"]);
        assert!(e.mat_edits.is_empty());
        e.mat_edits.insert("m/a.vmat_c".into(), mat(&["m/b.vtex_c"]));
        revert_textures(&mut e, None, None);
        assert!(e.tex_edits.is_empty() && e.mat_edits.is_empty());
    }

    #[test]
    fn a_material_edit_is_packed_and_undone() {
        let (_game, layers) = game_with("material", vec![("m/a.vmat_c".into(), b"old".to_vec())]);
        let mut e = Edits::default();
        let mut history = dl_workspace::History::new(30);
        history.checkpoint("add transparency".into(), e.clone());
        e.mat_edits.insert("m/a.vmat_c".into(), mat(&[]));
        assert_eq!(view_of(layers.clone(), &e).current("m/a.vmat_c").unwrap(), Blob::from_static(b"m"));
        assert_eq!(view_of(layers.clone(), &e).below(Kind::Texture, "m/a.vmat_c").unwrap(), Blob::from_static(b"old"));
        assert!(view_of(layers.clone(), &e).edits().contains_key("m/a.vmat_c"));
        let after = e.clone();
        let (_, back) = history.undo(e).unwrap();
        assert!(back.mat_edits.is_empty() && !back.same_as(&after));
        let (_, again) = history.redo(back).unwrap();
        assert!(again.same_as(&after));
    }

    const HEAD: &str = "m/head.vmat_c";
    const INVIS: &str = "m/invis.vmat_c";
    const SHARED: &str = "m/shared.vtex_c";
    const MASK: &str = "m/mask.vtex_c";

    fn png_of(img: &image::RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    // A 16x16 picture whose left half is clear.
    fn cut() -> Vec<u8> {
        png_of(&image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba([90, 160, 40, if x < 8 { 0 } else { 255 }])))
    }

    // An opaque pbr material naming the shared colour texture and outline mask.
    fn pbr_material(name: &str) -> Vec<u8> {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Version};
        let item = |n: &str, t: &str| Value::Object(vec![("m_name".into(), Value::String(n.into())), ("m_pValue".into(), Value::String(t.into()))]);
        let v = Value::Object(vec![
            ("m_materialName".into(), Value::String(name.into())),
            ("m_shaderName".into(), Value::String("pbr.vfx".into())),
            ("m_intParams".into(), Value::Array(vec![])),
            ("m_floatParams".into(), Value::Array(vec![])),
            ("m_textureParams".into(), Value::Array(vec![item("g_tColor", "m/shared.vtex"), item("g_tNprOutlineMask", "m/mask.vtex")])),
        ]);
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut buf = s2_resource::ResourceBuf::new(1);
        buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()).unwrap();
        buf.encode()
    }

    // Two opaque materials sharing a colour texture (metalness 200 in its alpha) and an outline mask, and `extra`.
    fn shared_game(tag: &str, extra: &[&str]) -> (Game, Arc<Layers>) {
        let texture =
            |a: u8| s2_texture::png_texture_from(&png_of(&image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 20, 30, a]))), s2_texture::Flags(0)).unwrap();
        let mask = s2_texture::ati1n_texture(&s2_texture::Image::rgba8(16, 16, [255, 0, 0, 255].repeat(256)).unwrap()).unwrap();
        let mut files =
            vec![(HEAD.into(), pbr_material("m/head.vmat")), (INVIS.into(), pbr_material("m/invis.vmat")), (SHARED.into(), texture(200)), (MASK.into(), mask)];
        files.extend(extra.iter().map(|p| (p.to_string(), texture(255))));
        game_with(tag, files)
    }

    // A patch as `texture_alpha` makes it: the colour texture and outline mask its reply names.
    fn alpha(layers: &Arc<Layers>, e: &mut Edits, path: &str) -> Vec<String> {
        let mp = material_patch(&view_of(layers.clone(), e), e, path, dl_preview::ColorInput::Alpha { png: &cut(), picture: None }, true).unwrap();
        let reply = std::iter::once(mp.color_path.clone()).chain(mp.outline.as_ref().map(|o| o.0.clone())).collect();
        store_patch(e, path, mp, None, vec![]);
        reply
    }

    fn pixel(vtex_c: &[u8], x: usize) -> [u8; 4] {
        let s2_texture::Pixels::Rgba8(px) = s2_texture::Texture::parse(vtex_c).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        px.as_chunks().0[x]
    }

    fn alpha_at(vtex_c: &[u8], x: usize) -> u8 {
        pixel(vtex_c, x)[3]
    }

    fn red_at(vtex_c: &[u8], x: usize) -> u8 {
        pixel(vtex_c, x)[0]
    }

    // Every material names textures whose content is right for it.
    fn right(layers: &Arc<Layers>, e: &Edits, step: &str) {
        use s2_material::{Kind as M, Material, Value as V};
        let v = view_of(layers.clone(), e);
        for path in [HEAD, INVIS] {
            let b = v.current(path).unwrap();
            let m = Material::parse(&b).unwrap();
            let tex = |slot: &str| match m.get(M::Texture, slot) {
                Some(V::Texture(t)) => v.current(&format!("{t}_c")).unwrap(),
                _ => panic!("{step}: {path} names no {slot}"),
            };
            if m.get(M::Int, "F_ALPHA_TEST") == Some(V::Int(1)) {
                let color = tex("g_tColor");
                assert_eq!((alpha_at(&color, 0), alpha_at(&color, 15)), (0, 255), "{step}: {path} shows its cut-out");
                assert!(red_at(&tex("g_tMetalness"), 0).abs_diff(200) <= 1, "{step}: {path} metalness");
                let outline = tex("g_tNprOutlineMask");
                assert_eq!((red_at(&outline, 0), red_at(&outline, 15)), (0, 255), "{step}: {path} outline follows the cut-out");
            } else {
                assert_eq!(tex("g_tColor"), v.original(SHARED).unwrap(), "{step}: {path} keeps the game's colour and metalness");
                assert_eq!(tex("g_tNprOutlineMask"), v.original(MASK).unwrap(), "{step}: {path} keeps the game's outline");
            }
        }
    }

    #[test]
    fn a_patch_never_writes_a_texture_another_material_names() {
        for (first, second) in [(HEAD, INVIS), (INVIS, HEAD)] {
            let (_game, layers) = shared_game(&format!("shared-{}", first.len()), &[]);
            let mut e = Edits::default();
            let mut history = dl_workspace::History::new(30);
            history.checkpoint("first".into(), e.clone());
            let undo_first = alpha(&layers, &mut e, first);
            right(&layers, &e, "first patch");
            history.checkpoint("second".into(), e.clone());
            alpha(&layers, &mut e, second);
            right(&layers, &e, "second patch");
            let both = e.clone();
            // History undo and redo of the second.
            let (_, back) = history.undo(e).unwrap();
            right(&layers, &back, "undo");
            let (_, again) = history.redo(back).unwrap();
            right(&layers, &again, "redo");
            // The page's undo of the first.
            let mut e = again;
            revert_textures(&mut e, Some(&undo_first), None);
            right(&layers, &e, "page undo of the first");
            assert!(e.mat_edits.contains_key(second));
            // A swap bringing the first material drops its patch.
            let mut e = both.clone();
            drop_built_on(&mut e, &[first.to_string()].into(), &Default::default());
            right(&layers, &e, "swap over the first");
            assert!(e.mat_edits.contains_key(second) && !e.mat_edits.contains_key(first));
            // Patching the first again after the second.
            let mut e = both;
            alpha(&layers, &mut e, first);
            right(&layers, &e, "first again");
        }
    }

    #[test]
    fn a_transparency_by_path_is_refused_where_opaque_materials_read_the_alpha() {
        let (_game, layers) = shared_game("by-path", &[]);
        let mut e = Edits::default();
        let refusal = opaque_users_refusal(&view_of(layers.clone(), &e), SHARED, None).unwrap_or_default();
        assert!(refusal.contains("m/head.vmat_c, m/invis.vmat_c") && refusal.contains("give the picture to the material"), "{refusal}");
        // Patched, both still read it opaque before the patch.
        alpha(&layers, &mut e, HEAD);
        alpha(&layers, &mut e, INVIS);
        assert!(opaque_users_refusal(&view_of(layers.clone(), &e), SHARED, None).is_some());
        // The mask is no colour texture.
        assert_eq!(opaque_users_refusal(&view_of(layers.clone(), &e), MASK, None), None);
        // A picture given to the material goes through the patch.
        let mp = material_patch(&view_of(layers.clone(), &e), &e, HEAD, dl_preview::ColorInput::Picture(&cut()), true).unwrap();
        store_patch(&mut e, HEAD, mp, None, vec![]);
        right(&layers, &e, "picture on the material");
    }

    #[test]
    fn new_texture_names_go_around_game_mod_and_edit_files() {
        let (_game, layers) = shared_game("names", &["m/head_color.vtex_c"]);
        let mut e = Edits::default();
        e.tex_edits.insert("m/head_metal.vtex_c".into(), tex());
        let mut written = alpha(&layers, &mut e, HEAD);
        written.extend(e.mat_edits[HEAD].textures.iter().cloned());
        written.sort();
        written.dedup();
        assert_eq!(written, ["m/head_color_2.vtex_c", "m/head_metal_2.vtex_c", "m/head_outline.vtex_c"]);
        assert_eq!(e.tex_edits["m/head_metal.vtex_c"].bytes, Blob::from_static(b"t"));
        // Patching it again takes its own names back.
        alpha(&layers, &mut e, HEAD);
        let mut again: Vec<&String> = e.mat_edits[HEAD].textures.iter().collect();
        again.sort();
        assert_eq!(again, ["m/head_color_2.vtex_c", "m/head_metal_2.vtex_c", "m/head_outline.vtex_c"]);
    }

    #[test]
    fn nothing_built_on_them_changes_nothing() {
        let mut e = Edits::default();
        e.phys_edits.insert("m/y.vmdl_c".into(), phys());
        let kept = e.clone();
        assert!(drop_built_on(&mut e, &["m/a.vtex_c".to_string()].into(), &Default::default()).is_empty());
        assert!(dl_workspace::Shared::ptr_eq(&e.phys_edits, &kept.phys_edits));
    }

    #[test]
    fn voice_events_follow_replace_mute_and_revert() {
        let file = hero_events();
        let (_game, layers, index) = voice_game("follow", &file);
        let both: BTreeSet<String> = [A, B].map(String::from).into();
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
        e.voice_edits.insert(B.into(), Blob::from(dl_voice::mint_silent(&clip(1, 88200, -1)).unwrap()));
        e.voice_muted.insert(B.into());
        sync_voice_events(&mut e, &layers, &index, &both).unwrap();
        let silence = f64::from((23040.0f64 / 44100.0) as f32);
        assert_eq!(durations(&e.voice_events[EVENTS]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(silence))]);
        // Both reverted: the game's file is what plays, so nothing is kept.
        e.voice_edits.remove(A);
        e.voice_edits.remove(B);
        e.voice_muted.remove(B);
        sync_voice_events(&mut e, &layers, &index, &both).unwrap();
        assert!(e.voice_events.is_empty());
    }

    #[test]
    fn an_events_file_nothing_can_be_read_from_refuses_the_edit() {
        let file = hero_events();
        let (_game, layers, index) = voice_game("damaged", &file[..40]);
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
        let err = sync_voice_events(&mut e, &layers, &index, &[A.to_string()].into()).unwrap_err();
        assert!(err.starts_with("soundevents/vo/hero_a.vsndevts_c: "), "{err}");
        assert!(e.voice_events.is_empty());
    }

    const OTHER: &str = "soundevents/hero/a.vsndevts_c";

    #[test]
    fn events_files_outside_the_voice_folder_follow_an_edit() {
        let (_game, layers) = game_with("outside", vec![(EVENTS.to_string(), hero_events()), (OTHER.to_string(), hero_events())]);
        let map = EventsMap::build(&layers);
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
        sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
        assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [OTHER, EVENTS]);
        assert_eq!(durations(&e.voice_events[OTHER]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(2.0))]);
    }

    #[test]
    fn a_damaged_events_file_anywhere_refuses_only_the_clips_it_names() {
        let named = |clip: &str| vec![("x", s2_kv3::Value::Object(vec![("vsnd_files".into(), s2_kv3::Value::String(clip.into()))]))];
        let torn = dl_voice::testdata::torn_events(named(B));
        let (_game, layers) = game_with("outside-damaged", vec![(EVENTS.to_string(), hero_events()), (OTHER.to_string(), torn)]);
        let map = EventsMap::build(&layers);
        let edited = |clips: &[&str]| {
            let mut e = Edits::default();
            for c in clips {
                e.voice_edits.insert(c.to_string(), Blob::from(clip(1, 22050, -1)));
            }
            e
        };
        let mut e = edited(&[A]);
        sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
        assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [EVENTS]);
        let mut e = edited(&[B]);
        let err = sync_voice_events(&mut e, &layers, &map, &[B.to_string()].into()).unwrap_err();
        assert!(err.starts_with(OTHER) && e.voice_events.is_empty(), "{err}");
        // Taking edits back goes on, and leaves no rebuilt copy of the damaged file.
        let mut e = edited(&[A, B]);
        e.voice_events.insert(OTHER.into(), Blob::from_static(b"old"));
        assert_eq!(follow_voice_events(&mut e, &layers, &map, &[B.to_string()].into()), [OTHER]);
        assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [EVENTS]);
    }

    #[test]
    fn a_loaded_save_rebuilds_its_events_files_from_the_game_under_it() {
        let (_old, layers, map) = voice_game("save-old", &hero_events());
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
        sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
        let dir = std::env::temp_dir().join(format!("df-voice-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::saves::write(&dir, Default::default(), &e, &|_, _| None, &mut Default::default()).unwrap();
        // The game changed an event no edit touches.
        let (_new, layers, map) = voice_game("save-new", &hero_events_with(3.0));
        let (back, notes) = load_saved(&dir, &layers, || Arc::new(map)).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(durations(&back.voice_events[EVENTS]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(3.0))]);
    }

    #[test]
    fn view_packs_events_with_clips() {
        let file = hero_events();
        let (_game, layers, _) = voice_game("view", &file);
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from_static(b"clip"));
        let kept = e.clone();
        e.voice_events.insert(EVENTS.into(), Blob::from_static(b"events"));
        assert!(!e.same_as(&kept));
        let v = view_of(layers, &e);
        assert_eq!(v.edits().into_keys().collect::<Vec<_>>(), [EVENTS, A]);
        assert_eq!(v.edit(Kind::Voice, EVENTS).unwrap(), "events");
    }

    #[test]
    fn a_swap_that_brings_an_edited_clip_puts_its_events_file_back() {
        let file = hero_events();
        let (_game, layers, index) = voice_game("swap", &file);
        let voice = (layers, Arc::new(index));
        let map = || voice.1.clone();
        let mut e = Edits::default();
        e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
        sync_voice_events(&mut e, &voice.0, &voice.1, &[A.to_string()].into()).unwrap();
        assert_eq!(e.voice_events.len(), 1);
        // A swap that brings another file leaves the events file as it is.
        let other = drop_built_on(&mut e, &Default::default(), &[B.to_string()].into());
        resync_dropped(&mut e, &voice.0, map, &other);
        assert_eq!(e.voice_events.len(), 1);
        let dropped = drop_built_on(&mut e, &Default::default(), &[A.to_string()].into());
        resync_dropped(&mut e, &voice.0, map, &dropped);
        assert_eq!(dropped.iter().map(|d| (d.kind, d.path.as_str())).collect::<Vec<_>>(), [("voice", A)]);
        assert!(e.voice_edits.is_empty() && e.voice_events.is_empty());
    }
}

#[cfg(test)]
mod loop_tests {
    #[test]
    fn a_loop_choice_goes_to_the_linked_slots_and_back_leaves_nothing() {
        let game = dl_vfx::anim::GraphSlot { index: 0, clip: String::new(), used_by: vec![], looping: true, linked: vec![1] };
        let mut loops = std::collections::BTreeMap::from([(4, false)]);
        super::choose_loop(&mut loops, &game, Some(false));
        assert_eq!(loops, [(0, false), (1, false), (4, false)].into());
        super::choose_loop(&mut loops, &game, Some(true));
        assert_eq!(loops, [(4, false)].into());
        super::choose_loop(&mut loops, &game, Some(false));
        super::choose_loop(&mut loops, &game, None);
        assert_eq!(loops, [(4, false)].into());
    }
}
