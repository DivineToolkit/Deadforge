//! Animations: which clip plays where, and swapping them.

use dl_model::{anim_graphs, anim_models};
use dl_workspace::{Blob, View};
use s2_vpk::Layers;
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

use super::{change, held, open_archive, physics, put, view, AnimEdit, AppState, Edits};

// ---------------------------------------------------------------------------------------
// Animations: which clip each animation graph slot plays, per hero.

#[derive(Serialize)]
pub(crate) struct AnimHero {
    variation: String,
    pub(crate) skeleton: String,
    /// The model the hero's graph moves, when it exists.
    pub(crate) model: Option<String>,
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
pub(crate) struct CameraReport {
    pub(crate) changed: Vec<String>,
    pub(crate) skipped: Vec<String>,
    /// What could not be checked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unread: Vec<String>,
    pub(crate) error: Option<String>,
}

/// Physics on `models` tuned again with its own settings after an edit below it changed (the
/// camera repair added or reverted); dropped when it no longer applies.
pub(crate) fn retune_physics(state: &AppState, of: u64, models: &[String]) -> Vec<String> {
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
            Ok(None) => {
                notes.push(format!("physics of {m} dropped, your settings change nothing in the model as it is now"));
                put(state, of, |g| drop(g.phys_edits.remove(m)))
            }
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
pub(crate) fn repair_menu_cameras(layers: &Layers, state: &AppState, of: u64, model: &str) -> (Option<CameraReport>, Vec<String>) {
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
    let r = match dl_model::anim::restore_menu_cameras(&mine, &game) {
        Ok(r) => r,
        Err(e) => return failed(e.to_string()),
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
        state.previews.clear();
    }
    let report = CameraReport { changed: r.repaired, skipped: r.skipped, unread: r.unread, error: None };
    ((report != CameraReport::default()).then_some(report), dropped)
}

/// Every hero with an animation graph, the ones the opened mod changes first.
#[tauri::command(async)]
pub(crate) fn anim_heroes(state: State<AppState>) -> Result<Vec<AnimHero>, String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let mut out = Vec::new();
    for (_, e) in layers.entries() {
        let p = e.path();
        if !(p.starts_with(dl_data::newest().paths.animation.hero_graph.as_str()) && p.ends_with(".vnmgraph_c")) {
            continue;
        }
        let Ok(b) = layers.read(p) else { continue };
        let Some((skeleton, variation)) = dl_model::anim::graph_skeleton(&b) else { continue };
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
pub(crate) struct AnimGraphRow {
    pub(crate) path: String,
    /// `hero_ui`, `hero_melee`, ... (with the variation's suffix, e.g. `hero_aim (ooc)`).
    pub(crate) name: String,
    pub(crate) edited: usize,
    /// What plays it: `Idle`, `HasPath`, `Reload`, ...
    roles: Vec<String>,
    helper: bool,
    /// Other heroes a change reaches too.
    shared: Vec<String>,
}

/// The animation graphs one hero plays, those of its helpers too.
#[tauri::command(async)]
pub(crate) fn anim_graphs(variation: String, state: State<AppState>) -> Result<Vec<AnimGraphRow>, String> {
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
pub(crate) struct AnimGraphView {
    pub(crate) info: dl_model::anim::GraphInfo,
    /// Original clip -> the clip it plays now.
    pub(crate) swaps: std::collections::BTreeMap<String, String>,
    /// Slot -> loop choice the user changed.
    pub(crate) loops: std::collections::BTreeMap<usize, bool>,
    /// Slots that take only clips that play by themselves, not additive ones.
    own_pose: Vec<usize>,
    /// The model that moves with the graph's skeleton, when there is one: a hero's helper has its own.
    pub(crate) model: Option<String>,
}

/// One graph's clip slots (as the original file has them) and the user's swaps.
#[tauri::command(async)]
pub(crate) fn anim_graph(path: String, state: State<AppState>) -> Result<AnimGraphView, String> {
    let layers = open_archive(&state)?;
    let b = layers.read(&path).map_err(|e| format!("{path}: {e}"))?;
    let info = dl_model::anim::graph_info(&b)?;
    let (swaps, loops) = state.edits().anim_edits.get(&path).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default();
    let own_pose = if is_menu(&path) {
        let game = game_graph(&layers, &path);
        let own = |s: &dl_model::anim::GraphSlot| game.as_ref().and_then(|g| g.slots.get(s.index)).map_or(&s.clip, |g| &g.clip).clone();
        let skel = read_skeleton(&layers, &info.skeleton).ok();
        let file = |s: &dl_model::anim::GraphSlot| skel.as_ref().and_then(|k| slot_clip(&layers, &format!("{}_c", own(s)), k));
        info.slots.iter().filter(|s| takes_only_poses(file(s).as_deref())).map(|s| s.index).collect()
    } else {
        Vec::new()
    };
    let model = graph_model(&state, &layers, &path, &info.skeleton);
    Ok(AnimGraphView { info, swaps, loops, own_pose, model })
}

#[derive(Serialize)]
pub(crate) struct AnimClip {
    /// As graphs name it: `models/.../clips/x.vnmclip`.
    pub(crate) clip: String,
    pub(crate) name: String,
    pub(crate) duration: f32,
    frames: u32,
    pub(crate) additive: bool,
    /// Most the clip turns the head away from rest relative to the neck (degrees).
    head_turn: Option<f32>,
    /// The user spread this clip's neck turn out (see `anim_soften`).
    softened: bool,
    /// Old-format animation built into the hero's model (not a clip file yet): its name there.
    /// Using it in a graph turns it into a clip file at `clip`.
    pub(crate) embedded: Option<String>,
    /// The 3D viewer finds it with the model the page shows.
    viewable: bool,
}

pub(crate) fn anim_models(state: &AppState, layers: &Arc<Layers>) -> Arc<anim_models::AnimModels> {
    let mut g = held(&state.anim_models);
    if let Some((_, m)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return m.clone();
    }
    let m = Arc::new(anim_models::AnimModels::read(layers));
    *g = Some((layers.clone(), m.clone()));
    m
}

/// The model of a skeleton no model names is the one beside it.
pub(crate) fn beside(layers: &Layers, skeleton: &str) -> Option<String> {
    skeleton.strip_suffix(".vnmskel").map(|m| format!("{m}.vmdl_c")).filter(|m| layers.contains(m))
}

pub(crate) fn model_of(state: &AppState, layers: &Arc<Layers>, skeleton: &str) -> Option<String> {
    anim_models(state, layers).of_skeleton(skeleton).map(String::from).or_else(|| beside(layers, skeleton))
}

fn graph_model(state: &AppState, layers: &Arc<Layers>, graph: &str, skeleton: &str) -> Option<String> {
    anim_models(state, layers).of_graph(graph, skeleton).map(String::from).or_else(|| beside(layers, skeleton))
}

/// The clip files made for the skeletons a model names.
pub(crate) fn clips_of_model(state: &AppState, layers: &Arc<Layers>, model: &str) -> Vec<String> {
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
pub(crate) fn neck_data(
    layers: &Layers,
    skeleton: &str,
    model: &str,
) -> Option<(dl_model::anim::AnimSkeleton, std::collections::HashMap<String, dl_model::anim::AnimQuat>)> {
    let skel = read_skeleton(layers, skeleton).ok()?;
    let rest = dl_model::anim::rest_rotations(&layers.read(model).ok()?).ok()?;
    Some((skel, rest))
}

pub(crate) fn read_skeleton(layers: &Layers, skeleton: &str) -> Result<dl_model::anim::AnimSkeleton, String> {
    Ok(dl_model::anim::decode_skeleton(&layers.read(&format!("{skeleton}_c")).map_err(|e| format!("{skeleton}: {e}"))?)?)
}

/// Skeleton -> the clip files made for it, wherever they lie: a hero's clips are not always beside its skeleton.
pub(crate) type ClipFiles = std::collections::BTreeMap<String, Vec<String>>;

pub(crate) fn clip_files(state: &AppState, layers: &Arc<Layers>) -> Arc<ClipFiles> {
    let mut g = held(&state.clip_files);
    if let Some((_, files)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return files.clone();
    }
    // `x.vnmclip+non_additive.vnmclip_c` are compiler by-products of additive clips.
    let paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.ends_with(".vnmclip_c") && !p.contains(".vnmclip+")).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let mut files = ClipFiles::new();
    std::thread::scope(|s| {
        let of = |p: &&str| Some((dl_model::anim::clip_skeleton(&layers.read(p).ok()?)?, p.to_string()));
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
pub(crate) fn template_clip(state: &AppState, layers: &Arc<Layers>, skel: &dl_model::anim::AnimSkeleton) -> Option<Blob> {
    let mut fallback = None;
    for p in clip_files(state, layers).get(skel.id())? {
        let Some((b, m)) = layers.read(p).ok().and_then(|b| dl_model::anim::clip_meta(&b).ok().map(|m| (b, m))) else { continue };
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
pub(crate) fn anim_clips(skeleton: String, model: Option<String>, state: State<AppState>) -> Result<Vec<AnimClip>, String> {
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
        let Ok(m) = dl_model::anim::clip_meta(&original) else { continue };
        let b = edited.get(p).map_or(&original[..], |x| &x[..]);
        let head_turn = neck.as_ref().and_then(|(sk, rest)| dl_model::anim::head_turn(b, sk, rest));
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
                .then(|| layers.read(&shown).map_or_else(|_| Default::default(), |b| dl_model::anim::embedded_names(&b).into_iter().map(|x| x.0).collect()));
            let taken: std::collections::BTreeSet<String> = out.iter().map(|c| c.name.clone()).collect();
            for (name, duration, additive) in dl_model::anim::embedded_names(&vm) {
                let file = if taken.contains(&name) { format!("{name}_legacy") } else { name.clone() };
                let path = format!("{dir}/{}/{file}.vnmclip_c", dl_data::newest().paths.animation.clips);
                let copy = || placed.iter().find(|(_, from)| from.0 == path).and_then(|(copy, _)| edited.get(copy));
                let head_turn = edited.get(&path).or_else(copy).and_then(|b| neck.as_ref().and_then(|(sk, rest)| dl_model::anim::head_turn(b, sk, rest)));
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
pub(crate) fn anim_soften(skeleton: String, clip: String, on: bool, embedded: Option<String>, state: State<AppState>) -> Result<Option<f32>, String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let path = format!("{}_c", clip.trim_end_matches("_c"));
    let model = model_of(&state, &layers, &skeleton);
    let (skel, rest) = model.and_then(|m| neck_data(&layers, &skeleton, &m)).ok_or("could not read this hero's skeleton or model")?;
    let out = match &embedded {
        Some(name) => converted(&state, &layers, &skeleton, name, None, on)?,
        None if on => dl_model::anim::soften_neck(&game_clip(&layers, &path)?, &skel, &rest, 0.35)?.into(),
        None => game_clip(&layers, &path)?,
    };
    let turn = dl_model::anim::head_turn(&out, &skel, &rest);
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
            dl_model::anim::place_clip(&src, &reference, &read_skeleton(layers, &skeleton)?)?.into()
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
    let mine = layers.read(graph).ok().and_then(|b| dl_model::anim::graph_info(&b).ok());
    let idx = mine.and_then(|m| m.slots.iter().find(|s| s.clip.eq_ignore_ascii_case(original)).map(|s| s.index));
    game.zip(idx).and_then(|(g, i)| g.slots.into_iter().find(|s| s.index == i)).map_or_else(|| original.to_string(), |s| s.clip)
}

/// A slot's own clip in the game. Some slots name one the game does not ship, an empty one or another character's:
/// nothing to stand in for.
fn slot_clip(layers: &Arc<Layers>, path: &str, skel: &dl_model::anim::AnimSkeleton) -> Option<Blob> {
    game_clip(layers, path).ok().filter(|b| dl_model::anim::clip_meta(b).is_ok_and(|m| m.skeleton == skel.id()))
}

fn game_graph(layers: &Layers, graph: &str) -> Option<dl_model::anim::GraphInfo> {
    let base = layers.base()?;
    dl_model::anim::graph_info(&base.read(base.get(graph)?).ok()?).ok()
}

/// Make a graph slot play another clip (`new` = None puts the original back). Always rebuilt
/// from the original file with every swap of that graph.
#[tauri::command(async)]
pub(crate) fn anim_swap(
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
    let sk = dl_model::anim::graph_info(&b)?.skeleton;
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
            let meta = dl_model::anim::clip_meta(&game_clip(&layers, &source)?)?;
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
    model.is_some_and(|vm| dl_model::anim::embedded_names(&vm).iter().any(|(n, _, adds)| *adds && n == name))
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
pub(crate) fn converted(state: &AppState, layers: &Arc<Layers>, skeleton: &str, name: &str, slot: Option<&[u8]>, soft: bool) -> Result<Blob, String> {
    let skel = read_skeleton(layers, skeleton)?;
    let any = if slot.is_none() { template_clip(state, layers, &skel) } else { None };
    let template = slot.or(any.as_deref()).ok_or("this hero has no clip files to start from")?;
    let model = model_of(state, layers, skeleton).ok_or("no model of this hero was found")?;
    let vm = layers.read(&model).map_err(|e| format!("{model}: {e}"))?;
    let clip = dl_model::anim::clip_from_embedded(template, &skel, &vm, name)?;
    if !soft {
        return Ok(clip.into());
    }
    Ok(dl_model::anim::soften_neck(&clip, &skel, &dl_model::anim::rest_rotations(&vm)?, 0.35)?.into())
}

fn is_menu(graph: &str) -> bool {
    graph.contains(dl_data::newest().paths.animation.menu_graph.as_str())
}

/// A menu slot shows the hero by itself, unless its own clip already only adds motion.
fn takes_only_poses(own: Option<&[u8]>) -> bool {
    !own.and_then(|b| dl_model::anim::clip_meta(b).ok()).is_some_and(|m| m.additive)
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
pub(crate) fn placed_copy_name(orig: &str, n: &str) -> String {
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
    let mut bytes = dl_model::anim::swap_clips(original, &pairs)?;
    for (&slot, &on) in &loops {
        bytes = dl_model::anim::set_slot_looping(&bytes, slot, on)?;
    }
    edits.insert(graph, AnimEdit { swaps, loops, bytes: bytes.into() });
    Ok(())
}

/// A loop choice goes to every slot that loops with this one; the game's own value drops them all.
fn choose_loop(loops: &mut std::collections::BTreeMap<usize, bool>, game: &dl_model::anim::GraphSlot, on: Option<bool>) {
    for &s in std::iter::once(&game.index).chain(&game.linked) {
        match on.filter(|v| *v != game.looping) {
            Some(v) => loops.insert(s, v),
            None => loops.remove(&s),
        };
    }
}

/// Make a graph slot loop or play once (`on` = None puts back what the game has).
#[tauri::command(async)]
pub(crate) fn anim_loop(graph: String, slot: usize, on: Option<bool>, state: State<AppState>) -> Result<(), String> {
    let of = state.mod_no();
    let layers = open_archive(&state)?;
    let b = layers.read(&graph).map_err(|e| format!("{graph}: {e}"))?;
    let info = dl_model::anim::graph_info(&b)?;
    let game = info.slots.get(slot).ok_or("no such slot")?;
    change(&state, of, |e| {
        let (swaps, mut loops) = e.anim_edits.get(&graph).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default();
        choose_loop(&mut loops, game, on);
        store_graph_edit(e, graph, &b, swaps, loops)
    })
}

/// Drop animation swaps (`None` = all graphs). Says which physics edits built on them had to go, and why.
#[tauri::command(async)]
pub(crate) fn anim_revert(graph: Option<String>, state: State<AppState>) -> Result<Vec<String>, String> {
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
        state.previews.clear();
        return Ok(notes);
    };
    put(&state, of, |e| {
        e.anim_edits.remove(&x);
        drop_unused_copies(e);
        Vec::new()
    })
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
}

#[cfg(test)]
mod loop_tests {
    #[test]
    fn a_loop_choice_goes_to_the_linked_slots_and_back_leaves_nothing() {
        let game = dl_model::anim::GraphSlot { index: 0, clip: String::new(), used_by: vec![], looping: true, linked: vec![1] };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, error, open, Files};
    use dl_model::anim::testdata as made;
    use serde_json::{json, Value};

    const SKELETON: &str = "models/heroes_x/ice/ice.vnmskel";
    const MODEL: &str = "models/heroes_x/ice/ice.vmdl_c";
    const BONES: [&str; 5] = ["root", "pelvis", "spine_3", "neck_0", "head"];
    const IDLE: &str = "models/heroes_x/ice/clips/idle.vnmclip";
    const LEAN: &str = "models/heroes_x/ice/clips/lean.vnmclip";
    const WAVE: &str = "models/heroes_x/ice/clips/wave.vnmclip";
    /// Another clip for the same skeleton, in another folder.
    const AWAY: &str = "models/heroes_x/far/clips/idle.vnmclip";
    /// A clip for another skeleton.
    const FAR: &str = "models/heroes_x/far/clips/jump.vnmclip";
    /// Named by a slot, but not in the game.
    const GONE: &str = "models/heroes_x/ice/clips/gone.vnmclip";
    /// The animation in the model, as a clip.
    const OLD: &str = "models/heroes_x/ice/clips/wave_legacy.vnmclip";

    fn main_graph() -> String {
        format!("{}ice.vnmgraph_c", dl_data::newest().paths.animation.hero_graph)
    }

    fn menu() -> String {
        let a = &dl_data::newest().paths.animation;
        format!("{}/{}.vnmgraph+ice.vnmgraph_c", a.hero_graph.rsplit_once('/').unwrap().0, a.menu_graph)
    }

    fn compiled(clip: &str) -> String {
        format!("{clip}_c")
    }

    /// A game with one hero, and a mod opened over it.
    fn hero() -> (Files, Harness) {
        let f = Files::new();
        let still = [[0.0, 0.0, 0.0, 1.0]; 5];
        let mut turned = still;
        turned[4] = [0.0, 0.0, 0.6, 0.8];
        let names = [main_graph(), menu()].map(|g| g.trim_end_matches("_c").to_string());
        f.game(vec![
            (main_graph(), made::graph(SKELETON, "ice", &[IDLE, WAVE])),
            (menu(), made::graph(SKELETON, "ice", &[IDLE, LEAN, GONE])),
            (compiled(SKELETON), made::skeleton(SKELETON, &BONES)),
            (MODEL.into(), made::model(SKELETON, &[&names[0], &names[1]], &BONES, "wave")),
            (compiled(IDLE), made::clip(SKELETON, &still, false)),
            (compiled(LEAN), made::clip(SKELETON, &still, true)),
            (compiled(WAVE), made::clip(SKELETON, &turned, false)),
            (compiled(AWAY), made::clip(SKELETON, &still, false)),
            (compiled(FAR), made::clip("models/heroes_x/far/far.vnmskel", &still, false)),
        ]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        (f, h)
    }

    fn changed(h: &Harness) -> Value {
        h.call("edited_paths", json!({})).ok().clone()
    }

    fn swap(graph: &str, slot: &str, new: Option<&str>, embedded: Option<&str>) -> Value {
        json!({ "graph": graph, "original": slot, "new": new, "embedded": embedded, "skeleton": SKELETON })
    }

    fn soften(clip: &str, on: bool, embedded: Option<&str>) -> Value {
        json!({ "skeleton": SKELETON, "clip": clip, "on": on, "embedded": embedded })
    }

    /// The clip a slot of an edited graph names.
    fn plays(h: &Harness, graph: &str, slot: usize) -> String {
        dl_model::anim::graph_info(&h.state().edits().anim_edits[graph].bytes).unwrap().slots[slot].clip.clone()
    }

    fn clips(h: &Harness) -> Vec<Value> {
        h.call("anim_clips", json!({ "skeleton": SKELETON })).ok().as_array().unwrap().clone()
    }

    fn turn_of(h: &Harness, clip: &str) -> (f64, bool) {
        let c = clips(h).into_iter().find(|c| c["clip"] == clip).unwrap();
        (c["head_turn"].as_f64().unwrap(), c["softened"].as_bool().unwrap())
    }

    #[test]
    fn a_hero_its_graphs_and_its_clips_are_listed() {
        let (_f, h) = hero();
        assert_eq!(h.call("anim_heroes", json!({})).ok(), &json!([{ "variation": "ice", "skeleton": SKELETON, "model": MODEL, "in_mod": false }]));
        let row = |path: String, name: &str, roles: &[&str]| json!({ "path": path, "name": name, "edited": 0, "roles": roles, "helper": false, "shared": [] });
        assert_eq!(h.call("anim_graphs", json!({ "variation": "Ice" })).ok(), &json!([row(main_graph(), "hero", &[]), row(menu(), "hero_ui", &["Menu"])]));
        assert_eq!(h.call("anim_graphs", json!({ "variation": "nobody" })).ok(), &json!([]));
        let slot = |i: usize, clip: &str| json!({ "index": i, "clip": clip, "used_by": [format!("Pose/{i}")], "looping": i == 0, "linked": [] });
        let info = json!({ "variation": "ice", "skeleton": SKELETON, "slots": [slot(0, IDLE), slot(1, LEAN), slot(2, GONE)] });
        let view = json!({ "info": info, "swaps": {}, "loops": {}, "own_pose": [0, 2], "model": MODEL });
        assert_eq!(h.call("anim_graph", json!({ "path": menu() })).ok(), &view);
        // Only a menu slot asks for a pose.
        assert_eq!(h.call("anim_graph", json!({ "path": main_graph() })).ok()["own_pose"], json!([]));
        let list = clips(&h);
        let short = |c: &Value| json!([c["name"], c["clip"], c["frames"], c["additive"], c["softened"], c["embedded"], c["viewable"]]);
        let file = |name: &str, clip: &str, additive: bool| json!([name, clip, 1, additive, false, null, true]);
        let expected = [
            file("idle", IDLE, false),
            file("idle (clips)", AWAY, false),
            file("lean", LEAN, true),
            file("wave", WAVE, false),
            json!(["wave_legacy", OLD, 0, false, false, "wave", true]),
        ];
        assert_eq!(list.iter().map(short).collect::<Vec<_>>(), expected);
        assert_eq!((&list[2]["head_turn"], &list[4]["head_turn"]), (&Value::Null, &Value::Null));
        assert!((turn_of(&h, WAVE).0 - 73.74).abs() < 0.1 && turn_of(&h, IDLE).0 < 0.1);
        assert!((list[4]["duration"].as_f64().unwrap() - 2.0 / 30.0).abs() < 1e-6);
        assert_eq!(h.call("anim_clips", json!({ "skeleton": "models/none.vnmskel" })).ok(), &json!([]));
        assert!(h.state().edits().is_empty(), "looking changes nothing");
    }

    #[test]
    fn a_swap_places_a_copy_that_follows_its_clip() {
        let (_f, h) = hero();
        let copy = placed_copy_name(IDLE, WAVE);
        assert_eq!(copy, "models/heroes_x/ice/clips/wave__at_idle.vnmclip");
        assert_eq!(edit(&h, "anim_swap", swap(&menu(), IDLE, Some(WAVE), None)).ok(), 1);
        assert_eq!((changed(&h), plays(&h, &menu(), 0)), (json!([menu(), compiled(&copy)]), copy.clone()));
        assert_eq!(h.call("anim_graph", json!({ "path": menu() })).ok()["swaps"], json!({ (IDLE): WAVE }));
        assert_eq!(h.call("anim_graphs", json!({ "variation": "ice" })).ok()[1]["edited"], 1);
        let bytes = || h.state().edits().clip_edits[&compiled(&copy)].to_vec();
        let was = bytes();
        let turn = edit(&h, "anim_soften", soften(WAVE, true, None)).ok().as_f64().unwrap();
        assert!((20.0..32.0).contains(&turn), "{turn}");
        assert!(turn_of(&h, WAVE).1);
        assert_ne!(bytes(), was);
        assert_eq!(changed(&h), json!([menu(), compiled(WAVE), compiled(&copy)]));
        assert!(edit(&h, "anim_soften", soften(WAVE, false, None)).ok().as_f64().unwrap() > 70.0);
        assert_eq!(bytes(), was);
        // In the slot's own place again: nothing is left.
        assert_eq!(edit(&h, "anim_swap", swap(&menu(), IDLE, None, None)).ok(), 0);
        assert!(h.state().edits().is_empty());
        // Where no menu frames the hero the clip plays as it is.
        assert_eq!(edit(&h, "anim_swap", swap(&main_graph(), IDLE, Some(WAVE), None)).ok(), 1);
        assert_eq!((changed(&h), plays(&h, &main_graph(), 0)), (json!([main_graph()]), WAVE.to_string()));
        assert_eq!(edit(&h, "anim_revert", json!({ "graph": main_graph() })).ok(), &json!([]));
        assert!(h.state().edits().is_empty());
    }

    #[test]
    fn an_animation_of_the_model_becomes_a_clip() {
        let (_f, h) = hero();
        edit(&h, "anim_swap", swap(&menu(), IDLE, Some(OLD), Some("wave"))).ok();
        let copy = compiled(&placed_copy_name(IDLE, OLD));
        assert_eq!(changed(&h), json!([menu(), copy]));
        assert_eq!(h.state().edits().converted.get(&compiled(OLD)).map(String::as_str), Some("wave"));
        // No clip stands in this slot: the clip itself plays.
        edit(&h, "anim_swap", swap(&menu(), GONE, Some(OLD), Some("wave"))).ok();
        assert_eq!((changed(&h), plays(&h, &menu(), 2)), (json!([menu(), compiled(OLD), copy]), OLD.to_string()));
        edit(&h, "anim_revert", json!({ "graph": menu() })).ok();
        assert!(h.state().edits().is_empty());
        edit(&h, "anim_soften", soften(OLD, true, Some("wave"))).ok();
        assert_eq!((changed(&h), turn_of(&h, OLD).1), (json!([compiled(OLD)]), true));
        edit(&h, "anim_soften", soften(OLD, false, Some("wave"))).ok();
        assert!(h.state().edits().is_empty());
        let e = error(edit(&h, "anim_soften", soften(OLD, true, Some("none"))));
        assert_eq!(e, "the model has no animation named none");
    }

    #[test]
    fn a_clip_that_cannot_play_in_a_slot_is_refused() {
        let (_f, h) = hero();
        let refused = |args: Value| error(edit(&h, "anim_swap", args));
        let foreign = |clip: &str| format!("\"{clip}\" is made for another character, so it can't play here. Pick one from the list.");
        assert_eq!(refused(swap(&menu(), IDLE, Some(FAR), None)), foreign("jump"));
        let mut other = swap(&menu(), IDLE, Some(WAVE), None);
        other["skeleton"] = json!("models/heroes_x/far/far.vnmskel");
        assert_eq!(refused(other), foreign("wave"));
        assert_eq!(
            refused(swap(&menu(), IDLE, Some(LEAN), None)),
            "\"lean\" only adds motion on top of another animation, so it can't play here by itself. Pick one without the \"additive\" tag."
        );
        assert!(refused(swap("no.vnmgraph_c", IDLE, Some(WAVE), None)).starts_with("no.vnmgraph_c: "));
        assert!(refused(swap(&menu(), IDLE, Some(GONE), None)).starts_with(&format!("{}: ", compiled(GONE))));
        assert_eq!(error(edit(&h, "anim_soften", soften(LEAN, true, None))), "additive clips are left alone");
        let e = error(edit(&h, "anim_soften", json!({ "skeleton": "models/none.vnmskel", "clip": WAVE, "on": true, "embedded": null })));
        assert_eq!(e, "could not read this hero's skeleton or model");
        assert!(error(h.call("anim_graph", json!({ "path": "no.vnmgraph_c" }))).starts_with("no.vnmgraph_c: "));
        assert!(h.state().edits().is_empty());
    }

    #[test]
    fn a_slot_loops_or_plays_once_until_put_back() {
        let (_f, h) = hero();
        let set = |slot: usize, on: Option<bool>| edit(&h, "anim_loop", json!({ "graph": menu(), "slot": slot, "on": on }));
        assert_eq!(set(0, Some(false)).ok(), &Value::Null);
        assert_eq!(h.call("anim_graph", json!({ "path": menu() })).ok()["loops"], json!({ "0": false }));
        assert!(!dl_model::anim::graph_info(&h.state().edits().anim_edits[&menu()].bytes).unwrap().slots[0].looping);
        // A swap keeps it.
        edit(&h, "anim_swap", swap(&menu(), GONE, Some(WAVE), None)).ok();
        assert_eq!(h.call("anim_graph", json!({ "path": menu() })).ok()["loops"], json!({ "0": false }));
        edit(&h, "anim_swap", swap(&menu(), GONE, None, None)).ok();
        assert_eq!(changed(&h), json!([menu()]));
        set(0, None).ok();
        assert!(h.state().edits().is_empty());
        assert_eq!(error(set(9, Some(true))), "no such slot");
    }

    #[test]
    fn without_a_mod_the_page_is_told_so() {
        let h = Harness::new();
        for (cmd, args) in [
            ("anim_heroes", json!({})),
            ("anim_graphs", json!({ "variation": "ice" })),
            ("anim_graph", json!({ "path": menu() })),
            ("anim_clips", json!({ "skeleton": SKELETON })),
            ("anim_soften", soften(WAVE, true, None)),
            ("anim_swap", swap(&menu(), IDLE, Some(WAVE), None)),
            ("anim_loop", json!({ "graph": menu(), "slot": 0, "on": true })),
        ] {
            assert_eq!(error(h.call(cmd, args)), "no VPK open", "{cmd}");
        }
    }

    #[test]
    fn a_change_that_ends_after_the_mod_was_left_is_dropped() {
        for (cmd, args) in [
            ("anim_soften", soften(WAVE, true, None)),
            ("anim_swap", swap(&menu(), IDLE, Some(WAVE), None)),
            ("anim_loop", json!({ "graph": menu(), "slot": 0, "on": false })),
        ] {
            let (f, h) = hero();
            let (two, game) = (f.a_mod("two_dir.vpk").display().to_string(), f.game_vpk().display().to_string());
            *held(&h.state().meanwhile) = Some(Box::new(move |s| drop(crate::open_mod(s, two, Some(game), true).unwrap())));
            assert_eq!(h.call(cmd, args), Reply::Err(json!(crate::LEFT)), "{cmd}");
            assert!(h.state().edits().is_empty(), "{cmd}");
        }
    }
}
