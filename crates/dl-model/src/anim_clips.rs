//! The clips that fit a skeleton: the files made for it and the old-format animations in its model. Reads them, and
//! makes changed ones.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use s2_vpk::Layers;
use serde::Serialize;

use crate::anim::{self, AnimQuat, AnimSkeleton};
use crate::anim_models::AnimModels;
use crate::Error;

/// How much of its turn a softened head keeps.
const KEEP: f32 = 0.35;

/// Skeleton -> the clip files made for it, wherever they lie: a hero's clips are not always beside its skeleton.
pub type ClipFiles = BTreeMap<String, Vec<String>>;

/// What a placed copy is made of: the source clip, the slot's own clip (both `_c` paths) and the skeleton.
pub type PlacedFrom = (String, String, String);
/// Copies of clips moved to where a slot's own clip stands, by their `_c` path.
pub type Placed = BTreeMap<String, PlacedFrom>;

/// An opened mod over the game. What takes long to read is asked for only where it is needed.
pub trait Opened {
    fn layers(&self) -> &Arc<Layers>;
    fn models(&self) -> Arc<AnimModels>;
    fn clip_files(&self) -> Arc<ClipFiles>;
}

/// The clip files of every skeleton.
pub fn read_clip_files(layers: &Layers) -> ClipFiles {
    // `x.vnmclip+non_additive.vnmclip_c` are compiler by-products of additive clips.
    let paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.ends_with(".vnmclip_c") && !p.contains(".vnmclip+")).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let mut files = ClipFiles::new();
    std::thread::scope(|s| {
        let of = |p: &&str| Some((anim::clip_skeleton(&layers.read(p).ok()?)?, p.to_string()));
        let parts: Vec<_> =
            paths.chunks(paths.len().div_ceil(threads).max(1)).map(|part| s.spawn(move || part.iter().filter_map(of).collect::<Vec<_>>())).collect();
        for (skeleton, path) in parts.into_iter().filter_map(|t| t.join().ok()).flatten() {
            files.entry(skeleton).or_default().push(path);
        }
    });
    files
}

/// The model of a skeleton no model names is the one beside it.
fn beside(layers: &Layers, skeleton: &str) -> Option<String> {
    skeleton.strip_suffix(".vnmskel").map(|m| format!("{m}.vmdl_c")).filter(|m| layers.contains(m))
}

pub fn model_of(o: &impl Opened, skeleton: &str) -> Option<String> {
    o.models().of_skeleton(skeleton).map(String::from).or_else(|| beside(o.layers(), skeleton))
}

/// The model that a graph of `skeleton` moves.
pub fn graph_model(o: &impl Opened, graph: &str, skeleton: &str) -> Option<String> {
    o.models().of_graph(graph, skeleton).map(String::from).or_else(|| beside(o.layers(), skeleton))
}

/// The clip files made for the skeletons a model names.
pub fn clips_of_model(o: &impl Opened, model: &str) -> Vec<String> {
    let models = o.models();
    let skeletons = models.skeletons(model);
    if skeletons.is_empty() {
        return Vec::new();
    }
    let files = o.clip_files();
    skeletons.iter().filter_map(|s| files.get(s)).flatten().cloned().collect()
}

pub fn read_skeleton(layers: &Layers, skeleton: &str) -> Result<AnimSkeleton, Error> {
    anim::decode_skeleton(&layers.read(&format!("{skeleton}_c")).map_err(|e| format!("{skeleton}: {e}"))?)
}

/// What `head_turn` and `soften_neck` need for a skeleton: its bones and its model's rest rotations.
pub fn neck_data(layers: &Layers, skeleton: &str, model: &str) -> Option<(AnimSkeleton, HashMap<String, AnimQuat>)> {
    let skel = read_skeleton(layers, skeleton).ok()?;
    let rest = anim::rest_rotations(&layers.read(model).ok()?).ok()?;
    Some((skel, rest))
}

/// A clip as the game has it: an opened mod may hold an edited copy, and edits always start from the game's file.
pub fn game_clip(layers: &Layers, path: &str) -> Result<Vec<u8>, Error> {
    let game = layers.base().and_then(|b| b.get(path).map(|e| b.read(e)));
    Ok(game.unwrap_or_else(|| layers.read(path)).map_err(|e| format!("{path}: {e}"))?)
}

/// `idle` of `models/.../idle.vnmclip_c`.
pub(crate) fn clip_stem(clip: &str) -> &str {
    clip.rsplit('/').next().unwrap_or(clip).trim_end_matches("_c").trim_end_matches(".vnmclip")
}

#[derive(Debug, Serialize)]
pub struct AnimClip {
    /// As graphs name it: `models/.../clips/x.vnmclip`.
    pub clip: String,
    pub name: String,
    pub duration: f32,
    pub frames: u32,
    pub additive: bool,
    /// Most the clip turns the head away from rest relative to the neck (degrees).
    pub head_turn: Option<f32>,
    /// The user spread this clip's neck turn out.
    pub softened: bool,
    /// Old-format animation built into the hero's model (not a clip file yet): its name there.
    /// Using it in a graph turns it into a clip file at `clip`.
    pub embedded: Option<String>,
    /// The 3D viewer finds it with the model the page shows.
    pub viewable: bool,
}

/// What the user did to clips, by their `_c` path.
pub struct ClipEdits<'a, B> {
    pub files: &'a BTreeMap<String, B>,
    pub soft: &'a BTreeSet<String>,
    pub placed: &'a Placed,
}

/// Clips that fit a skeleton: the files made for it, and the old-format animations in its model. `shown` is the model
/// the page shows, when that is another. `elsewhere` names the clips that lie elsewhere than beside a model.
pub fn list<B: AsRef<[u8]>>(
    o: &impl Opened,
    skeleton: &str,
    shown: Option<String>,
    edits: &ClipEdits<B>,
    elsewhere: impl for<'a> Fn(&str, Vec<String>, &'a [String]) -> Vec<(String, &'a str)>,
) -> Vec<AnimClip> {
    let layers = o.layers();
    // Leftovers of the game's own work name a skeleton that is not there: no clip fits.
    let Ok(own) = read_skeleton(layers, skeleton) else { return Vec::new() };
    let source = model_of(o, skeleton);
    let neck = source.as_deref().and_then(|m| neck_data(layers, skeleton, m));
    let turn = |b: &[u8]| neck.as_ref().and_then(|(skel, rest)| anim::head_turn(b, skel, rest));
    let shown = shown.or_else(|| source.clone()).unwrap_or_else(|| format!("{}.vmdl_c", skeleton.trim_end_matches(".vnmskel")));
    let found = o.models().skeletons(&shown).iter().any(|s| s.eq_ignore_ascii_case(skeleton));
    let files = o.clip_files();
    // Two characters may share a folder (a hero and a small helper).
    let paths = files.get(own.id()).map_or(&[][..], Vec::as_slice);
    // Of two clips of one name, the one beside the model keeps the plain name: as the viewer lists them.
    let folder = layers.read_dir(&format!("{}/clips", shown.rsplit_once('/').map_or("", |(d, _)| d)));
    let near: Vec<&str> = folder.files.iter().map(|(_, e)| e.path()).filter(|p| p.ends_with(".vnmclip_c")).collect();
    let far = elsewhere(&shown, near.iter().map(|p| clip_stem(p).to_string()).collect(), paths);
    let near = paths.iter().filter(|p| near.contains(&p.as_str())).map(|p| (clip_stem(p).to_string(), p.as_str(), true));
    let mut out = Vec::new();
    for (name, p, viewable) in near.chain(far.into_iter().map(|(name, p)| (name, p, found))) {
        let Ok(original) = layers.read(p) else { continue };
        let Ok(m) = anim::clip_meta(&original) else { continue };
        out.push(AnimClip {
            clip: p.trim_end_matches("_c").to_string(),
            name,
            duration: m.duration,
            frames: m.frames,
            additive: m.additive,
            head_turn: turn(edits.files.get(p).map_or(&original[..], |b| b.as_ref())),
            softened: edits.soft.contains(p),
            embedded: None,
            viewable,
        });
    }
    // Without any clip file there is nothing to give a new one its shape.
    if let Some(model) = source.filter(|_| !out.is_empty()) {
        let taken: BTreeSet<&str> = out.iter().map(|c| c.name.as_str()).collect();
        let old = stored(layers, skeleton, &model, &shown, &taken, edits, turn);
        out.extend(old);
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The old-format animations inside a hero's model: usable once turned into clip files.
fn stored<B: AsRef<[u8]>>(
    layers: &Layers,
    skeleton: &str,
    model: &str,
    shown: &str,
    taken: &BTreeSet<&str>,
    edits: &ClipEdits<B>,
    turn: impl Fn(&[u8]) -> Option<f32>,
) -> Vec<AnimClip> {
    let Ok(bytes) = layers.read(model) else { return Vec::new() };
    let playable: Option<BTreeSet<String>> =
        (shown != model).then(|| layers.read(shown).map_or_else(|_| Default::default(), |b| anim::embedded_names(&b).into_iter().map(|x| x.0).collect()));
    let dir = skeleton.rsplit_once('/').map_or("", |(d, _)| d);
    let one = |(name, duration, additive): (String, f32, bool)| {
        let file = if taken.contains(name.as_str()) { format!("{name}_legacy") } else { name.clone() };
        let path = format!("{dir}/{}/{file}.vnmclip_c", dl_data::newest().paths.animation.clips);
        let copy = || edits.placed.iter().find(|(_, from)| from.0 == path).and_then(|(copy, _)| edits.files.get(copy));
        AnimClip {
            clip: path.trim_end_matches("_c").to_string(),
            name: file,
            duration,
            frames: 0,
            additive,
            head_turn: edits.files.get(&path).or_else(copy).and_then(|b| turn(b.as_ref())),
            softened: edits.soft.contains(&path),
            viewable: playable.as_ref().is_none_or(|p| p.contains(&name)),
            embedded: Some(name),
        }
    };
    anim::embedded_names(&bytes).into_iter().map(one).collect()
}

/// A clip of `skel`, to build another in its shape: one that plays on its own when there is any.
pub fn template_clip(o: &impl Opened, skel: &AnimSkeleton) -> Option<Vec<u8>> {
    let mut fallback = None;
    for p in o.clip_files().get(skel.id())? {
        let Some((b, m)) = o.layers().read(p).ok().and_then(|b| anim::clip_meta(&b).ok().map(|m| (b, m))) else { continue };
        if !m.additive {
            return Some(b);
        }
        fallback.get_or_insert(b);
    }
    fallback
}

/// Whether the model's old-format animation `name` only adds motion.
pub(crate) fn embedded_adds(o: &impl Opened, skeleton: &str, name: &str) -> bool {
    let model = model_of(o, skeleton).and_then(|m| o.layers().read(&m).ok());
    model.is_some_and(|vm| anim::embedded_names(&vm).iter().any(|(n, _, adds)| *adds && n == name))
}

/// The model's old-format animation `name` as a clip that stands where `slot` does; without a slot, in the shape of any clip.
pub fn converted(o: &impl Opened, skeleton: &str, name: &str, slot: Option<&[u8]>, soft: bool) -> Result<Vec<u8>, Error> {
    let layers = o.layers();
    let skel = read_skeleton(layers, skeleton)?;
    let any = if slot.is_none() { template_clip(o, &skel) } else { None };
    let template = slot.or(any.as_deref()).ok_or("this hero has no clip files to start from")?;
    let model = model_of(o, skeleton).ok_or("no model of this hero was found")?;
    let vm = layers.read(&model).map_err(|e| format!("{model}: {e}"))?;
    let clip = anim::clip_from_embedded(template, &skel, &vm, name)?;
    if !soft {
        return Ok(clip);
    }
    anim::soften_neck(&clip, &skel, &anim::rest_rotations(&vm)?, KEEP)
}

/// The clip at `path`, or the model's animation `embedded` as that clip, with its head turn spread over the neck and
/// upper spine (`on`) or as it was; and how far its head turns now.
pub fn soften(o: &impl Opened, skeleton: &str, path: &str, embedded: Option<&str>, on: bool) -> Result<(Vec<u8>, Option<f32>), Error> {
    let layers = o.layers();
    let (skel, rest) = model_of(o, skeleton).and_then(|m| neck_data(layers, skeleton, &m)).ok_or("could not read this hero's skeleton or model")?;
    let clip = match embedded {
        Some(name) => converted(o, skeleton, name, None, on)?,
        None if on => anim::soften_neck(&game_clip(layers, path)?, &skel, &rest, KEEP)?,
        None => game_clip(layers, path)?,
    };
    let turn = anim::head_turn(&clip, &skel, &rest);
    Ok((clip, turn))
}

/// The copy `from` tells of, made again. Its source is the model's animation `embedded`, softened or not, else the
/// file `edited`, else the game's.
pub fn placed_clip(o: &impl Opened, from: &PlacedFrom, embedded: Option<&str>, soft: bool, edited: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    let (source, slot, skeleton) = from;
    let layers = o.layers();
    let reference = game_clip(layers, slot)?;
    if let Some(name) = embedded {
        return converted(o, skeleton, name, Some(&reference), soft);
    }
    let clip = edited.map_or_else(|| game_clip(layers, source), |b| Ok(b.to_vec()))?;
    anim::place_clip(&clip, &reference, &read_skeleton(layers, skeleton)?)
}
