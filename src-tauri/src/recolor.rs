//! Recoloring and hiding effects.

use dl_voice::VoiceIndex;
use s2_vpk::{Layers, Origin, VpkEntry};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

use super::particle_edit::Recolor;
use super::{effect_edit, held, keep_voices, open_archive, particle_edit, playable, put, view_of, AppState, Voices};

pub(crate) fn before_look(state: &AppState, path: &str) -> Result<Vec<u8>, String> {
    let (_, layers, edits) = state.now()?;
    particle_edit::before_look(&view_of(layers, &edits), path, &edits)
}

/// Colors inside one `.vpcf_c`, before any recolor. Read only.
#[tauri::command(async)]
pub(crate) fn vfx_scan(path: String, state: State<AppState>) -> Result<Vec<dl_vfx::Slot>, String> {
    let bytes = before_look(&state, &path)?;
    dl_vfx::scan_vpcf(&bytes).map_err(|e| format!("{path}: cannot read particle data: {e}"))
}

/// The decoded particle data as JSON text, to see what a file really holds.
#[tauri::command(async)]
pub(crate) fn vfx_raw(path: String, state: State<AppState>) -> Result<String, String> {
    let bytes = before_look(&state, &path)?;
    dl_vfx::raw_json(&bytes, 60_000).map_err(|e| format!("{path}: {e}"))
}

#[derive(Serialize)]
pub(crate) struct VfxFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    /// `mod` (in the opened VPK) or `game` (only the game VPK has it).
    pub(crate) origin: String,
    /// Hero this particle belongs to, judged from its folder or file name.
    pub(crate) hero: Option<String>,
    /// Colors found. Only counted for the opened VPK's own files; `None` for game files.
    pub(crate) colors: Option<usize>,
    pub(crate) error: Option<String>,
    /// Neither the game nor the mod has it: a copy, or one whose file is gone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    only_edit: bool,
}

#[derive(Serialize)]
pub(crate) struct VfxList {
    /// Heroes whose game particles are added (the chosen ones, else the detected ones).
    pub(crate) heroes: Vec<String>,
    /// Heroes the opened VPK is for, judged from its own file paths.
    pub(crate) detected: Vec<String>,
    /// Every known hero, to pick more from.
    pub(crate) all_heroes: Vec<String>,
    pub(crate) files: Vec<VfxFile>,
    /// The opened VPK is the game itself: nothing in it is the creator's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    whole_game: bool,
}

/// Among the chosen heroes: every effect of the game.
const EVERY_EFFECT: &str = "*";

/// Hero names, taken from the game's voice events. Built once and kept.
fn known_heroes(state: &State<AppState>, layers: &Arc<Layers>) -> Vec<String> {
    if let Some(v) = held(&state.voice).as_ref() {
        return v.full.heroes();
    }
    match VoiceIndex::build(layers) {
        Ok(full) => {
            let heroes = full.heroes();
            keep_voices(state, layers, Voices { full: Arc::new(full), shown: None, scope: None });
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
pub(crate) fn vfx_list(include_game: bool, heroes: Option<Vec<String>>, state: State<AppState>) -> Result<VfxList, String> {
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

#[derive(Serialize)]
pub(crate) struct VfxApplied {
    pub(crate) path: String,
    pub(crate) changed: usize,
    pub(crate) skipped: usize,
    pub(crate) error: Option<String>,
    pub(crate) hidden: bool,
    /// Made by the recolor page, not only by the effect editor.
    pub(crate) look: bool,
    /// Another number with every change of the effect editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<u32>,
}

impl VfxApplied {
    /// Nothing is different.
    pub(crate) fn none(path: &str) -> Self {
        Self { path: path.to_owned(), changed: 0, skipped: 0, error: None, hidden: false, look: false, own: None }
    }
}

/// Recolor these particle files (applying again replaces the last recolor) and keep the new files
/// until packed. A file whose colors do not change is left out.
#[tauri::command(async)]
pub(crate) fn vfx_apply(paths: Vec<String>, recolor: Recolor, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::set_look(&state, paths, |l| (l.recolor, l.heat) = (Some(recolor.clone()), None))
}

/// Give these particle files a color that changes over each particle's life ("temperature":
/// white-hot, yellow, orange, red...). Builds on a recolor already saved for the file.
#[tauri::command(async)]
pub(crate) fn vfx_heat(paths: Vec<String>, stops: Vec<dl_vfx::heat::Stop>, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::set_look(&state, paths, |l| l.heat = Some(stops.clone()))
}

/// Recolors waiting to be packed.
#[tauri::command]
pub(crate) fn vfx_edits(state: State<AppState>) -> Vec<VfxApplied> {
    state.edits().vfx_edits.iter().map(|(p, e)| e.applied(p)).collect()
}

/// Switch these particle files off: they still load, but draw nothing in game. Kept until
/// packed like a recolor (and undone the same way, with `vfx_revert`).
#[tauri::command(async)]
pub(crate) fn vfx_hide(paths: Vec<String>, state: State<AppState>) -> Result<Vec<VfxApplied>, String> {
    particle_edit::hide(&state, paths)
}

/// Drop saved recolors and show hidden effects again (`None` = all of them). What the effect editor changed stays.
#[tauri::command]
pub(crate) fn vfx_revert(paths: Option<Vec<String>>, state: State<AppState>) -> Result<(), String> {
    put(&state, state.mod_no(), |e| {
        let paths = paths.unwrap_or_else(|| e.vfx_edits.keys().cloned().collect());
        for p in paths {
            if let Some(own) = e.vfx_edits.remove(&p).and_then(|x| x.own) {
                e.vfx_edits.insert(p, own.alone());
            }
        }
    })
}
