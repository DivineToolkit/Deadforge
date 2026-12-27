//! What the app holds while it runs: the opened mod, its edits, and the ways to read and change them.

use dl_model::{anim_graphs, anim_models};
use dl_voice::{EventsMap, VoiceIndex};
use dl_workspace::{Blob, Kind, Shared, View};
use s2_vpk::Layers;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::State;

use super::particle_edit::VfxEdit;
use super::{ability_data, backups, cache, effect, effect_edit, extra, game, images, physics, previews, select, ClipFiles, Packed, Prepared, Stamp};

#[derive(Default)]
pub(crate) struct AppState {
    /// `Arc` so slow commands can clone the handle and release the lock while they work.
    /// The opened (mod) VPK with the game VPK underneath it, if one was found.
    pub(crate) vpk: Mutex<Option<Arc<Layers>>>,
    pub(crate) game: game::Game,
    pub(crate) viewer: Mutex<Viewer>,
    /// Models built ahead of time (or shown before), so the viewer opens them at once.
    pub(crate) previews: previews::Previews<Prepared>,
    /// The voicelines of the open VPK (read on first use).
    pub(crate) voice: Mutex<Option<Voices>>,
    /// Which events files name each clip (built on the first voice edit).
    pub(crate) voice_events_map: Mutex<Option<(Arc<Layers>, Arc<EventsMap>)>>,
    /// The clip files of each skeleton (built when the animation page first asks).
    pub(crate) clip_files: Mutex<Option<(Arc<Layers>, Arc<ClipFiles>)>>,
    /// What the models of heroes and their helpers name (built when an animation page or a model first asks).
    pub(crate) anim_models: Mutex<Option<(Arc<Layers>, Arc<anim_models::AnimModels>)>>,
    /// The animation graphs of every hero (built when the Animations page first asks).
    pub(crate) anim_graphs: Mutex<Option<(Arc<Layers>, Arc<anim_graphs::AnimGraphs>)>>,
    /// Every edit of the opened mod, kept in memory until packed. One lock, so a snapshot of the
    /// edits is never torn between two kinds.
    pub(crate) store: Mutex<Edits>,
    /// Which mod is open, counted up under the store's lock when one is opened.
    pub(crate) mod_no: std::sync::atomic::AtomicU64,
    pub(crate) select: select::Cached,
    /// Undo history, unsaved-changes flag and the extractor's game VPK.
    pub(crate) history: extra::History,
    /// Pictures and models of the game kept on disk, when the user wants that.
    pub(crate) cache: Arc<cache::Cache>,
    /// Pictures already drawn that the page has not fetched yet.
    pub(crate) drawn: images::Drawn,
    /// The page holds changes it has not applied yet (sliders).
    pub(crate) page_pending: std::sync::atomic::AtomicBool,
    /// Files in the addons folder this app backed up or wrote since it started.
    pub(crate) packed: Mutex<std::collections::HashMap<std::path::PathBuf, Packed>>,
    /// The opened file, while the edits lie on the backup of it and not on the pack that is there now.
    pub(crate) replaced: Mutex<Option<backups::Replaced>>,
    /// Held by a command that moves or replaces the opened file or its save.
    pub(crate) files: Mutex<()>,
    /// What is in the packs of the addons folder and their backups, for each state of a file.
    pub(crate) contents: Mutex<std::collections::HashMap<std::path::PathBuf, (Stamp, Option<String>)>>,
    /// The Effects page's effect.
    pub(crate) effect: effect::Playing,
    /// The effect files being edited.
    pub(crate) effect_edit: effect_edit::Editing,
    /// Run once where a command is about to write, or a save has written.
    #[cfg(test)]
    pub(crate) meanwhile: Mutex<Option<Meanwhile>>,
}

/// What the viewer window shows.
#[derive(Default)]
pub(crate) struct Viewer {
    /// The model that is open in it.
    pub(crate) model: Option<Arc<Prepared>>,
    /// The model it should show when it starts.
    pub(crate) target: Option<String>,
    /// A clip it should play once its model is loaded.
    pub(crate) clip: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Voices {
    /// Every hero's lines.
    pub(crate) full: Arc<VoiceIndex>,
    /// Those of the mod's heroes, or of the chosen ones; not there before the page asks.
    pub(crate) shown: Option<Arc<VoiceIndex>>,
    /// The heroes the user chose (`None` = the detected ones).
    pub(crate) scope: Option<Vec<String>>,
}

#[cfg(test)]
pub(crate) type Meanwhile = Box<dyn FnOnce(&AppState) + Send>;

/// What a creator is told of an edit that ended after its mod was left.
pub(crate) const LEFT: &str = "This change was not finished when you opened a mod, so it was dropped. Nothing was put into the mod you have open now.";

impl AppState {
    /// The edits as they are now; the lock is let go at once.
    pub(crate) fn edits(&self) -> Edits {
        held(&self.store).clone()
    }

    /// The number of the opened mod: what a command takes first, and gives back when it writes.
    pub(crate) fn mod_no(&self) -> u64 {
        self.mod_no.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The edits to write to, while mod number `of` is still the open one.
    pub(crate) fn edits_of(&self, of: u64) -> Result<std::sync::MutexGuard<'_, Edits>, String> {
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
    pub(crate) fn now(&self) -> Result<(u64, Arc<Layers>, Edits), String> {
        let g = held(&self.store);
        let layers = held(&self.vpk).clone().ok_or("no VPK open")?;
        Ok((self.mod_no(), layers, g.clone()))
    }

    #[cfg(test)]
    pub(crate) fn let_happen(&self) {
        let f = held(&self.meanwhile).take();
        if let Some(f) = f {
            f(self);
        }
    }
}

/// Every edit of the opened mod. A clone shares every map, so an undo step costs a few pointers;
/// a map is copied when it is first changed after a clone.
#[derive(Clone, Default)]
pub(crate) struct Edits {
    /// Clips the user replaced: `.vsnd_c` path -> the new compiled file.
    pub(crate) voice_edits: Shared<std::collections::BTreeMap<String, Blob>>,
    /// The edits above that are silence (muted), not the user's own audio.
    pub(crate) voice_muted: Shared<std::collections::BTreeSet<String>>,
    /// Sound event files whose `vsnd_duration` follows the edited clips: `.vsndevts_c` path -> the rebuilt file.
    pub(crate) voice_events: Shared<std::collections::BTreeMap<String, Blob>>,
    /// Recolored particle files: `.vpcf_c` path -> the new file and how many colors changed.
    pub(crate) vfx_edits: Shared<std::collections::BTreeMap<String, VfxEdit>>,
    /// Textures given a new alpha or picture, hero titles and name files: path -> the rebuilt file
    /// and how much of it is see-through.
    pub(crate) tex_edits: Shared<std::collections::BTreeMap<String, TexEdit>>,
    /// Materials rewritten by an alpha patch: `.vmat_c` path -> the new file and the texture edits made with it.
    pub(crate) mat_edits: Shared<std::collections::BTreeMap<String, MatEdit>>,
    /// Animation graph variations with swapped clips: graph path -> swaps (original clip -> new
    /// clip) and the rebuilt file.
    pub(crate) anim_edits: Shared<std::collections::BTreeMap<String, AnimEdit>>,
    /// Clips re-encoded with their neck turn spread out, placed copies and the camera repair:
    /// path -> new file.
    pub(crate) clip_edits: Shared<std::collections::BTreeMap<String, Blob>>,
    /// Which of `clip_edits` have their neck twist softened.
    pub(crate) soft_clips: Shared<std::collections::BTreeSet<String>>,
    /// Old-format animations turned into clips: `.vnmclip_c` path -> their name in the model.
    pub(crate) converted: Shared<std::collections::BTreeMap<String, String>>,
    /// Copies of clips moved to where a slot's own clip stands: copy `.vnmclip_c`
    /// path -> (source clip `_c` path, slot clip `_c` path, skeleton).
    pub(crate) placed_clips: Shared<std::collections::BTreeMap<String, (String, String, String)>>,
    /// Replaced models: target `.vmdl_c` path -> the new model and the files it brings along.
    pub(crate) model_edits: Shared<std::collections::BTreeMap<String, ModelEdit>>,
    /// Models with tuned physics: `.vmdl_c` path -> the rebuilt model and its settings.
    pub(crate) phys_edits: Shared<std::collections::BTreeMap<String, physics::PhysEdit>>,
    /// The game's ability data with other effects named in it: its path -> the rebuilt file and the names.
    pub(crate) data_edits: Shared<std::collections::BTreeMap<String, ability_data::DataEdit>>,
    /// Which loaded save they go on from; 0 = none. An undo step keeps its own.
    pub(crate) line: u64,
}

impl Edits {
    /// Every map is the very one `other` holds, so nothing was written between the two.
    pub(crate) fn same_as(&self, other: &Edits) -> bool {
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

    pub(crate) fn is_empty(&self) -> bool {
        self.voice_edits.is_empty()
            && self.voice_muted.is_empty()
            && self.voice_events.is_empty()
            && self.vfx_edits.is_empty()
            && self.tex_edits.is_empty()
            && self.mat_edits.is_empty()
            && self.anim_edits.is_empty()
            && self.clip_edits.is_empty()
            && self.soft_clips.is_empty()
            && self.converted.is_empty()
            && self.placed_clips.is_empty()
            && self.model_edits.is_empty()
            && self.phys_edits.is_empty()
            && self.data_edits.is_empty()
    }

    /// The same edits, or none in both.
    pub(crate) fn is_like(&self, other: &Edits) -> bool {
        self.same_as(other) || (self.is_empty() && other.is_empty())
    }
}

#[derive(Clone)]
pub(crate) struct ModelEdit {
    /// Where the new model came from (a VPK or a `.vmdl_c` on disk) and its path there.
    pub(crate) source: String,
    pub(crate) model: String,
    /// Path -> bytes, the new model under the target path included.
    pub(crate) files: std::collections::BTreeMap<String, Blob>,
    /// Files the new model names that neither the source nor the opened mod / game has.
    pub(crate) missing: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct AnimEdit {
    pub(crate) swaps: std::collections::BTreeMap<String, String>,
    /// Data slot -> loop it (true) or play once and hold (false), when the user changed it.
    pub(crate) loops: std::collections::BTreeMap<usize, bool>,
    pub(crate) bytes: Blob,
}

#[derive(Clone)]
pub(crate) struct TexEdit {
    pub(crate) bytes: Blob,
    pub(crate) transparent: f32,
    /// The image file its colours come from.
    pub(crate) picture: Option<Blob>,
    /// A PNG's transparency was put into it.
    pub(crate) alpha: bool,
    /// Every material whose picture belongs in it -> that material's colour texture, which may be this one.
    pub(crate) given: std::collections::BTreeMap<String, String>,
}

impl TexEdit {
    pub(crate) fn new(bytes: Blob, transparent: f32) -> Self {
        Self { bytes, transparent, picture: None, alpha: false, given: Default::default() }
    }

    /// Whether the picture in the texture at `path` is that of `material`. A save from before `given` does not say.
    pub(crate) fn shows(&self, path: &str, material: &str) -> bool {
        self.given.is_empty() || self.given.contains_key(material) || self.given.values().any(|t| t == path)
    }
}

/// A material and the texture edits that go with it: reverting or dropping one drops them all.
#[derive(Clone)]
pub(crate) struct MatEdit {
    pub(crate) bytes: Blob,
    pub(crate) textures: std::collections::BTreeSet<String>,
}

/// Lets the model exporter find materials and textures: the files as they are now, every edit included.
pub(crate) struct VpkResolver(pub(crate) View);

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
pub(crate) fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The bytes of every entry of one edit map.
pub(crate) fn files<T>(m: &std::collections::BTreeMap<String, T>, bytes: impl Fn(&T) -> &Blob) -> Vec<(String, Blob)> {
    m.iter().map(|(p, e)| (p.clone(), bytes(e).clone())).collect()
}

/// The opened mod over the game with every edit on top, in the order a pack applies them.
pub(crate) fn view(state: &AppState) -> Result<View, String> {
    let layers = held(&state.vpk).clone().ok_or_else(|| "no VPK open".to_string())?;
    Ok(view_of(layers, &state.edits()))
}

/// `layers` with the edits `e` on top.
pub(crate) fn view_of(layers: Arc<Layers>, e: &Edits) -> View {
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

pub(crate) fn open_archive(state: &State<AppState>) -> Result<Arc<Layers>, String> {
    held(&state.vpk).clone().ok_or_else(|| "no VPK open".to_string())
}

/// Whether an edit changed this file (or, for a folder listed as `L:dir|suffix`, one in it).
pub(crate) fn edited(v: &View, path: &str) -> bool {
    match path.strip_prefix("L:").and_then(|p| p.split_once('|')) {
        Some((dir, _)) => v.edited_under(dir),
        None => v.is_edited(path),
    }
}

/// Runs `f` on the edits of mod number `of` and keeps what it did only when it succeeds.
pub(crate) fn change<T>(state: &AppState, of: u64, f: impl FnOnce(&mut Edits) -> Result<T, String>) -> Result<T, String> {
    let mut g = state.edits_of(of)?;
    let mut e = g.clone();
    let r = f(&mut e)?;
    *g = e;
    held(&state.history.steps).edited();
    Ok(r)
}

/// Runs `f` on the edits of mod number `of`, the one its command began on; what it wrote is unsaved.
pub(crate) fn put<T>(state: &AppState, of: u64, f: impl FnOnce(&mut Edits) -> T) -> Result<T, String> {
    let mut g = state.edits_of(of)?;
    let r = f(&mut g);
    held(&state.history.steps).edited();
    Ok(r)
}

/// The changes waiting to be packed, as a person counts them.
#[derive(Serialize)]
pub(crate) struct EditCounts {
    pub(crate) voice_edits: usize,
    /// Recoloured or hidden effect files.
    pub(crate) vfx_edits: usize,
    /// Pictures, titles and names; a patched material with its textures is one.
    pub(crate) tex_edits: usize,
    /// Graphs with swapped clips or changed looping.
    pub(crate) anim_edits: usize,
    /// Clips changed themselves; the copies a swap makes belong to the swap.
    pub(crate) clip_edits: usize,
    /// Models with their camera points put back.
    camera_edits: usize,
    pub(crate) model_edits: usize,
    pub(crate) phys_edits: usize,
    /// Abilities that play an effect of the mod's own.
    pub(crate) data_edits: usize,
}

impl EditCounts {
    pub(crate) fn of(e: &Edits) -> EditCounts {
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

    pub(crate) fn total(&self) -> usize {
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
