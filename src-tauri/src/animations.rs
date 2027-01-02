//! The Animations page's commands: which clip plays where, and swapping them. The work is in `dl_model`.

use dl_model::anim_clips::{self, ClipEdits, Opened};
use dl_model::anim_graphs::{self, AnimGraphRow, AnimGraphs, UnreadGraph};
use dl_model::anim_models::AnimModels;
use dl_model::anim_slots::{self, Wish};
use s2_vpk::Layers;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::{self, run_blocking, Progress};
use super::{change, held, open_archive, physics, put, view, AnimEdit, AppState, Edits};

pub(crate) use dl_model::anim_clips::ClipFiles;
#[cfg(test)]
pub(crate) use dl_model::{
    anim_clips::{neck_data, read_skeleton},
    anim_slots::placed_copy_name,
};

/// The opened mod. What its files say is read once and kept until another is opened.
struct Mod<'a> {
    state: &'a AppState,
    layers: Arc<Layers>,
}

type Kept<T> = Mutex<Option<(Arc<Layers>, Arc<T>)>>;

fn kept<T>(of: &Kept<T>, layers: &Arc<Layers>, read: impl FnOnce() -> T) -> Arc<T> {
    let Ok(x) = kept_if(of, layers, || Ok::<_, std::convert::Infallible>(read()));
    x
}

/// A read that ends early keeps nothing.
fn kept_if<T, E>(of: &Kept<T>, layers: &Arc<Layers>, read: impl FnOnce() -> Result<T, E>) -> Result<Arc<T>, E> {
    let mut g = held(of);
    if let Some((_, x)) = g.as_ref().filter(|(l, _)| Arc::ptr_eq(l, layers)) {
        return Ok(x.clone());
    }
    let x = Arc::new(read()?);
    *g = Some((layers.clone(), x.clone()));
    Ok(x)
}

impl Opened for Mod<'_> {
    fn layers(&self) -> &Arc<Layers> {
        &self.layers
    }

    fn models(&self) -> Arc<AnimModels> {
        kept(&self.state.anim_models, &self.layers, || AnimModels::read(&self.layers))
    }

    fn clip_files(&self) -> Arc<ClipFiles> {
        kept(&self.state.clip_files, &self.layers, || anim_clips::read_clip_files(&self.layers))
    }
}

impl Mod<'_> {
    fn graphs(&self, job: &dyn Progress) -> Result<Arc<AnimGraphs>, AppError> {
        let models = self.models();
        kept_if(&self.state.anim_graphs, &self.layers, || {
            let step = |done: usize, total: usize, path: &str| job.step(done, total, path.rsplit('/').next().unwrap_or(path));
            AnimGraphs::read(&self.layers, &models, step).ok_or_else(AppError::cancelled)
        })
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, AppError> {
        Ok(self.layers.read(path).map_err(|e| format!("{path}: {e}"))?)
    }
}

fn opened<'a>(state: &'a State<AppState>) -> Result<Mod<'a>, AppError> {
    Ok(Mod { layers: open_archive(state)?, state })
}

/// The clip files made for the skeletons a model names.
pub(crate) fn clips_of_model(state: &AppState, layers: &Arc<Layers>, model: &str) -> Vec<String> {
    anim_clips::clips_of_model(&Mod { state, layers: layers.clone() }, model)
}

#[cfg(test)]
pub(crate) fn clip_files(state: &AppState, layers: &Arc<Layers>) -> Arc<ClipFiles> {
    Mod { state, layers: layers.clone() }.clip_files()
}

#[cfg(test)]
pub(crate) fn template_clip(state: &AppState, layers: &Arc<Layers>, skel: &dl_model::anim::AnimSkeleton) -> Option<Vec<u8>> {
    anim_clips::template_clip(&Mod { state, layers: layers.clone() }, skel)
}

#[derive(Serialize)]
pub(crate) struct AnimHero {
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
    /// Its graphs that could not be read, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unread: Vec<UnreadGraph>,
}

/// Camera points put back as the game has them, and those that could not be, with why.
#[derive(Debug, Default, PartialEq, Serialize)]
pub(crate) struct CameraReport {
    changed: Vec<String>,
    skipped: Vec<String>,
    /// What could not be checked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unread: Vec<String>,
    pub(crate) error: Option<String>,
    /// Only looked at: nothing was put back yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    waiting: bool,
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
/// Without `put` it only says what it would do.
pub(crate) fn repair_menu_cameras(layers: &Layers, state: &AppState, of: u64, model: &str, put: bool) -> (Option<CameraReport>, Vec<String>) {
    // A swapped model is packed as the swap brought it.
    let e = state.edits();
    if e.model_edits.contains_key(model) {
        return (None, vec![]);
    }
    let r = match dl_model::anim::repair_menu_cameras(layers, model) {
        Ok(Some(r)) => r,
        Ok(None) => return (None, vec![]),
        Err(e) => return (Some(CameraReport { error: Some(e.into()), ..Default::default() }), vec![]),
    };
    let mut dropped = vec![];
    // The report is always about the bytes that get packed.
    let stored = e.clip_edits.get(model);
    let waiting = r.bytes.as_deref() != stored.map(|b| &b[..]);
    if waiting && put {
        let put = super::put(state, of, |g| match r.bytes {
            Some(fixed) => drop(g.clip_edits.insert(model.to_string(), fixed.into())),
            None => drop(g.clip_edits.remove(model)),
        });
        if put.is_err() {
            return (None, vec![]);
        }
        dropped = retune_physics(state, of, &[model.to_string()]);
        state.previews.clear();
    }
    let report = CameraReport { changed: r.repaired, skipped: r.skipped, unread: r.unread, error: None, waiting: waiting && !put };
    ((report != CameraReport::default()).then_some(report), dropped)
}

/// Every hero with an animation graph, the ones the opened mod changes first. `repair`: the models whose menu cameras are
/// put back as the game has them (all of them when it is left out); the others are only looked at.
#[tauri::command]
pub(crate) async fn anim_heroes<R: Runtime>(app: AppHandle<R>, repair: Option<Vec<String>>) -> Result<Vec<AnimHero>, AppError> {
    jobs::run(app, "animations", move |state, job| heroes(state, job, repair.as_deref())).await
}

fn heroes(state: &State<AppState>, job: &dyn Progress, repair: Option<&[String]>) -> Result<Vec<AnimHero>, AppError> {
    let of = state.mod_no();
    let o = opened(state)?;
    let found = anim_graphs::heroes(&o, |done, total, hero| job.step(done, total, hero)).ok_or_else(AppError::cancelled)?;
    let graphs = o.graphs(job)?;
    // No stopping from here on: physics that a repair drops is told only once.
    let mut out = Vec::new();
    for h in found {
        let (cameras, physics_dropped) = match &h.model {
            Some(m) if h.in_mod => repair_menu_cameras(&o.layers, state, of, m, repair.is_none_or(|r| r.contains(m))),
            _ => (None, vec![]),
        };
        let more = graphs.unread_of(&h.variation).iter().filter(|u| h.unread.as_ref().is_none_or(|main| main.path != u.path)).cloned();
        let unread = h.unread.iter().cloned().chain(more).collect();
        out.push(AnimHero { variation: h.variation, skeleton: h.skeleton, model: h.model, in_mod: h.in_mod, cameras, physics_dropped, unread });
    }
    out.sort_by(|a, b| b.in_mod.cmp(&a.in_mod).then(a.variation.cmp(&b.variation)));
    out.dedup_by(|a, b| a.variation == b.variation);
    Ok(out)
}

/// The animation graphs one hero plays, those of its helpers too.
#[tauri::command]
pub(crate) async fn anim_graphs<R: Runtime>(app: AppHandle<R>, variation: String) -> Result<Vec<AnimGraphRow>, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let o = opened(&state)?;
        let edits = state.edits().anim_edits;
        Ok::<_, AppError>(o.graphs(&())?.rows(&variation, |g| edits.get(g).map_or(0, |e| e.swaps.len())))
    })
    .await
}

#[derive(Serialize)]
pub(crate) struct AnimGraphView {
    info: dl_model::anim::GraphInfo,
    /// Original clip -> the clip it plays now.
    swaps: BTreeMap<String, String>,
    /// Slot -> loop choice the user changed.
    loops: BTreeMap<usize, bool>,
    /// Slots that take only clips that play by themselves, not additive ones.
    own_pose: Vec<usize>,
    /// The model that moves with the graph's skeleton, when there is one: a hero's helper has its own.
    model: Option<String>,
}

/// One graph's clip slots (as the original file has them) and the user's swaps.
#[tauri::command]
pub(crate) async fn anim_graph<R: Runtime>(app: AppHandle<R>, path: String) -> Result<AnimGraphView, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let o = opened(&state)?;
        let info = dl_model::anim::graph_info(&o.read(&path)?)?;
        let (swaps, loops) = choices(&state.edits(), &path);
        let own_pose = anim_slots::own_pose(&o.layers, &path, &info);
        let model = anim_clips::graph_model(&o, &path, &info.skeleton);
        Ok::<_, AppError>(AnimGraphView { info, swaps, loops, own_pose, model })
    })
    .await
}

/// The swaps and loop choices made in a graph.
fn choices(e: &Edits, graph: &str) -> (BTreeMap<String, String>, BTreeMap<usize, bool>) {
    e.anim_edits.get(graph).map(|e| (e.swaps.clone(), e.loops.clone())).unwrap_or_default()
}

/// Clips that fit a skeleton: the files made for it, and the old-format animations in its model.
/// `model` is the one the page shows, when that is another.
#[tauri::command]
pub(crate) async fn anim_clips<R: Runtime>(app: AppHandle<R>, skeleton: String, model: Option<String>) -> Result<Vec<anim_clips::AnimClip>, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let o = opened(&state)?;
        let e = state.edits();
        let edits = ClipEdits { files: &e.clip_edits, soft: &e.soft_clips, placed: &e.placed_clips };
        Ok::<_, AppError>(anim_clips::list(&o, &skeleton, model, &edits, dl_preview::clips_elsewhere))
    })
    .await
}

/// Spread a clip's head turn over the neck and upper spine (`on`), or put the clip back.
/// The head still faces the same way; a bare neck no longer wrings at one spot.
#[tauri::command]
pub(crate) async fn anim_soften<R: Runtime>(
    app: AppHandle<R>,
    skeleton: String,
    clip: String,
    on: bool,
    embedded: Option<String>,
) -> Result<Option<f32>, AppError> {
    run_blocking(move || soften(&app.state(), &skeleton, &clip, on, embedded)).await
}

fn soften(state: &State<AppState>, skeleton: &str, clip: &str, on: bool, embedded: Option<String>) -> Result<Option<f32>, AppError> {
    let of = state.mod_no();
    let o = opened(state)?;
    let path = format!("{}_c", clip.trim_end_matches("_c"));
    let (bytes, turn) = anim_clips::soften(&o, skeleton, &path, embedded.as_deref(), on)?;
    change(state, of, |e| {
        if on {
            e.soft_clips.insert(path.clone());
        } else {
            e.soft_clips.remove(&path);
        }
        if on || embedded.is_some() {
            e.clip_edits.insert(path.clone(), bytes.into());
        } else {
            e.clip_edits.remove(&path);
        }
        if let Some(name) = embedded {
            e.converted.insert(path.clone(), name);
        }
        drop_unused(e);
        refresh_placed(&o, e, &path)
    })?;
    Ok(turn)
}

/// Make a graph slot play another clip (`new` = None puts the original back). Always rebuilt
/// from the original file with every swap of that graph.
#[tauri::command]
pub(crate) async fn anim_swap<R: Runtime>(
    app: AppHandle<R>,
    graph: String,
    original: String,
    new: Option<String>,
    embedded: Option<String>,
    skeleton: Option<String>,
) -> Result<usize, AppError> {
    run_blocking(move || {
        let new = new.filter(|n| !n.eq_ignore_ascii_case(&original));
        let wish = Wish { graph: &graph, original: &original, new: new.as_deref(), embedded: embedded.as_deref(), skeleton: skeleton.as_deref() };
        swap(&app.state(), &wish)
    })
    .await
}

fn swap(state: &State<AppState>, wish: &Wish) -> Result<usize, AppError> {
    let of = state.mod_no();
    let o = opened(state)?;
    let b = o.read(wish.graph)?;
    let plan = anim_slots::plan_swap(&o, &b, wish)?;
    let n = change(state, of, |e| {
        if let Some((path, name)) = plan.made {
            if plan.copy.is_none() {
                let clip = anim_clips::converted(&o, &plan.skeleton, &name, None, e.soft_clips.contains(&path))?;
                e.clip_edits.insert(path.clone(), clip.into());
            }
            e.converted.insert(path, name);
        }
        let source = plan.copy.as_ref().map(|(_, from)| from.0.clone());
        if let Some((path, from)) = plan.copy {
            e.soft_clips.remove(&path);
            e.placed_clips.insert(path, from);
        }
        let (mut swaps, loops) = choices(e, wish.graph);
        match wish.new {
            Some(n) => swaps.insert(wish.original.to_string(), n.to_string()),
            None => swaps.remove(wish.original),
        };
        let n = swaps.len();
        store_graph(e, wish.graph, &b, swaps, loops)?;
        drop_unused(e);
        if let Some(s) = source {
            refresh_placed(&o, e, &s)?;
        }
        Ok(n)
    })?;
    Ok(n)
}

/// Rebuild the placed copies of `source` from what it is now (softened or not).
fn refresh_placed(o: &Mod, e: &mut Edits, source: &str) -> Result<(), String> {
    let placed: Vec<_> = e.placed_clips.iter().filter(|(_, from)| from.0 == source).map(|(copy, from)| (copy.clone(), from.clone())).collect();
    for (copy, from) in placed {
        let (embedded, edited) = (e.converted.get(source).map(String::as_str), e.clip_edits.get(source).map(|b| &b[..]));
        let clip = anim_clips::placed_clip(o, &from, embedded, e.soft_clips.contains(source), edited)?;
        e.clip_edits.insert(copy, clip.into());
    }
    Ok(())
}

/// Placed copies no graph plays any more go, and converted clips nothing plays or softened.
fn drop_unused(e: &mut Edits) {
    let gone = anim_slots::unused(e.anim_edits.values().flat_map(|a| &a.swaps), &e.placed_clips, &e.converted, &e.soft_clips);
    for k in &gone.copies {
        e.placed_clips.remove(k);
    }
    for k in gone.copies.iter().chain(&gone.clips) {
        e.clip_edits.remove(k);
    }
    for k in &gone.converted {
        e.converted.remove(k);
    }
}

/// Keeps a graph made of its original file, the user's swaps and loop choices; without any, the edit goes.
fn store_graph(e: &mut Edits, graph: &str, original: &[u8], swaps: BTreeMap<String, String>, loops: BTreeMap<usize, bool>) -> Result<(), String> {
    match anim_slots::rebuild(original, &swaps, &loops, &e.placed_clips)? {
        Some(bytes) => drop(e.anim_edits.insert(graph.to_string(), AnimEdit { swaps, loops, bytes: bytes.into() })),
        None => drop(e.anim_edits.remove(graph)),
    }
    Ok(())
}

/// Make a graph slot loop or play once (`on` = None puts back what the game has).
#[tauri::command]
pub(crate) async fn anim_loop<R: Runtime>(app: AppHandle<R>, graph: String, slot: usize, on: Option<bool>) -> Result<(), AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let of = state.mod_no();
        let b = opened(&state)?.read(&graph)?;
        let info = dl_model::anim::graph_info(&b)?;
        let game = info.slots.get(slot).ok_or("no such slot")?;
        change(&state, of, |e| {
            let (swaps, mut loops) = choices(e, &graph);
            anim_slots::choose_loop(&mut loops, game, on);
            store_graph(e, &graph, &b, swaps, loops)
        })?;
        Ok::<_, AppError>(())
    })
    .await
}

/// Drop animation swaps (`None` = all graphs). Says which physics edits built on them had to go, and why.
#[tauri::command]
pub(crate) async fn anim_revert<R: Runtime>(app: AppHandle<R>, graph: Option<String>) -> Result<Vec<String>, AppError> {
    run_blocking(move || revert(&app.state(), graph)).await
}

fn revert(state: &State<AppState>, graph: Option<String>) -> Result<Vec<String>, AppError> {
    let of = state.mod_no();
    if let Some(graph) = graph {
        put(state, of, |e| {
            e.anim_edits.remove(&graph);
            drop_unused(e);
        })?;
        return Ok(Vec::new());
    }
    let repaired = put(state, of, |e| {
        let repaired: Vec<String> = e.clip_edits.keys().filter(|p| p.ends_with(".vmdl_c")).cloned().collect();
        e.anim_edits.clear();
        e.clip_edits.clear();
        e.soft_clips.clear();
        e.converted.clear();
        e.placed_clips.clear();
        repaired
    })?;
    // Physics built on a repaired model follows it back.
    let notes = retune_physics(state, of, &repaired);
    state.previews.clear();
    Ok(notes)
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
    fn a_hero_whose_graphs_cannot_be_read_is_listed_with_the_files() {
        let (f, h) = hero();
        let well = h.call("anim_heroes", json!({})).ok()[0].clone();
        assert!(well.get("unread").is_none());
        let goo = main_graph().replace("+ice", "+goo");
        for (n, (junk, left)) in [(vec![main_graph(), menu()], 0), (vec![main_graph()], 1), (vec![menu()], 1)].into_iter().enumerate() {
            let vpk = f.0.join("mods").join(format!("junk{n}_dir.vpk"));
            let mut files: Vec<_> = junk.iter().map(|g| (g.clone(), b"this is no graph at all, only text".to_vec())).collect();
            files.push((goo.clone(), made::graph("models/heroes_x/goo/goo.vnmskel", "goo", &[IDLE])));
            s2_vpk::write_vpk(&vpk, &files).unwrap();
            open(&h, &f, &vpk);
            let list = h.call("anim_heroes", json!({})).ok().clone();
            assert_eq!((list.as_array().unwrap().len(), &list[0]["variation"], &list[1]["variation"]), (2, &json!("goo"), &json!("ice")));
            assert!(list[0].get("unread").is_none(), "{list}");
            assert_eq!((&list[1]["model"], &list[1]["in_mod"]), (&json!(MODEL), &json!(false)));
            let unread = list[1]["unread"].as_array().unwrap();
            assert_eq!(unread.iter().map(|u| u["path"].as_str().unwrap()).collect::<Vec<_>>(), junk);
            assert!(unread.iter().all(|u| !u["why"].as_str().unwrap().is_empty()), "{list}");
            assert_eq!(h.call("anim_graphs", json!({ "variation": "ice" })).ok().as_array().unwrap().len(), left);
            assert_eq!(h.call("anim_graphs", json!({ "variation": "goo" })).ok().as_array().unwrap().len(), 1);
        }
    }

    #[test]
    fn a_listing_that_is_stopped_ends_there() {
        struct Stop;
        impl Progress for Stop {
            fn step(&self, _: usize, _: usize, _: &str) -> std::ops::ControlFlow<()> {
                std::ops::ControlFlow::Break(())
            }
        }
        let (_f, h) = hero();
        let e = heroes(&h.state(), &Stop, None).map(|_| ()).unwrap_err();
        assert_eq!(e.kind(), crate::error::ErrorKind::Cancelled);
    }

    #[test]
    fn a_listing_stopped_while_its_graphs_are_read_ends_there_and_can_be_read_again() {
        /// Stops at the first graph; tells what it heard.
        #[derive(Default)]
        struct Heard(Mutex<Vec<String>>, bool);
        impl Progress for Heard {
            fn step(&self, _: usize, total: usize, item: &str) -> std::ops::ControlFlow<()> {
                held(&self.0).push(format!("{total} {item}"));
                if self.1 && item.ends_with(".vnmgraph_c") {
                    return std::ops::ControlFlow::Break(());
                }
                std::ops::ControlFlow::Continue(())
            }
        }
        let (_f, h) = hero();
        let graphs = |x: &Heard| held(&x.0).iter().filter(|s| s.ends_with(".vnmgraph_c")).count();
        let e = heroes(&h.state(), &Heard(Mutex::default(), true), None).map(|_| ()).unwrap_err();
        assert_eq!(e.kind(), crate::error::ErrorKind::Cancelled);
        assert!(held(&h.state().anim_graphs).is_none());
        // Read to the end, and not again.
        for told in [2, 0] {
            let job = Heard::default();
            assert_eq!(heroes(&h.state(), &job, None).unwrap().len(), 1);
            assert_eq!(graphs(&job), told, "{:?}", held(&job.0));
        }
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
