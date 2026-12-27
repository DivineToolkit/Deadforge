//! The clip slots of an animation graph: what may play in one, and the graph with the user's choices in it.

use std::collections::{BTreeMap, BTreeSet};

use s2_vpk::Layers;

use crate::anim::{self, AnimSkeleton, GraphInfo, GraphSlot};
use crate::anim_clips::{clip_stem, embedded_adds, game_clip, read_skeleton, Opened, Placed, PlacedFrom};
use crate::Error;

fn is_menu(graph: &str) -> bool {
    graph.contains(dl_data::newest().paths.animation.menu_graph.as_str())
}

/// A menu slot shows the hero by itself, unless its own clip already only adds motion.
fn takes_only_poses(own: Option<&[u8]>) -> bool {
    !own.and_then(|b| anim::clip_meta(b).ok()).is_some_and(|m| m.additive)
}

fn game_graph(layers: &Layers, graph: &str) -> Option<GraphInfo> {
    let base = layers.base()?;
    anim::graph_info(&base.read(base.get(graph)?).ok()?).ok()
}

/// A slot's own clip in the game. Some slots name one the game does not ship, an empty one or another character's:
/// nothing to stand in for.
fn slot_clip(layers: &Layers, path: &str, skel: &AnimSkeleton) -> Option<Vec<u8>> {
    game_clip(layers, path).ok().filter(|b| anim::clip_meta(b).is_ok_and(|m| m.skeleton == skel.id()))
}

/// The clip a graph slot plays in the game itself, for the slot that plays `original` in the
/// opened mod. A mod that already swapped the slot (or a pack opened from an earlier test)
/// would otherwise hand its own converted clip back as the template and position reference.
fn game_slot_clip(layers: &Layers, graph: &str, original: &str) -> String {
    let game = game_graph(layers, graph);
    let mine = layers.read(graph).ok().and_then(|b| anim::graph_info(&b).ok());
    let idx = mine.and_then(|m| m.slots.iter().find(|s| s.clip.eq_ignore_ascii_case(original)).map(|s| s.index));
    game.zip(idx).and_then(|(g, i)| g.slots.into_iter().find(|s| s.index == i)).map_or_else(|| original.to_string(), |s| s.clip)
}

/// Slots that take only clips that play by themselves, not additive ones.
pub fn own_pose(layers: &Layers, graph: &str, info: &GraphInfo) -> Vec<usize> {
    if !is_menu(graph) {
        return Vec::new();
    }
    let game = game_graph(layers, graph);
    let own = |s: &GraphSlot| game.as_ref().and_then(|g| g.slots.get(s.index)).map_or(&s.clip, |g| &g.clip).clone();
    let skel = read_skeleton(layers, &info.skeleton).ok();
    let file = |s: &GraphSlot| skel.as_ref().and_then(|k| slot_clip(layers, &format!("{}_c", own(s)), k));
    info.slots.iter().filter(|s| takes_only_poses(file(s).as_deref())).map(|s| s.index).collect()
}

/// A swap the user asks for: `new` (none: the slot's own again) is to play where the opened mod plays `original`.
pub struct Wish<'a> {
    pub graph: &'a str,
    pub original: &'a str,
    pub new: Option<&'a str>,
    /// `new` is this old-format animation of the hero's model.
    pub embedded: Option<&'a str>,
    /// The skeleton `new` was listed for.
    pub skeleton: Option<&'a str>,
}

/// What a swap needs besides the graph. Paths end in `_c`.
#[derive(Debug, PartialEq)]
pub struct Swap {
    pub skeleton: String,
    /// The clip an old-format animation becomes, and the animation's name.
    pub made: Option<(String, String)>,
    /// The copy of the clip that stands where the slot's own does.
    pub copy: Option<(String, PlacedFrom)>,
}

/// Checks a swap in the graph file `bytes`; refused where the clip cannot play.
pub fn plan_swap(o: &impl Opened, bytes: &[u8], wish: &Wish) -> Result<Swap, Error> {
    let layers = o.layers();
    let slot = format!("{}_c", game_slot_clip(layers, wish.graph, wish.original).trim_end_matches("_c"));
    // The game plays nothing where a clip of another skeleton sits.
    let skeleton = anim::graph_info(bytes)?.skeleton;
    let mut plan = Swap { skeleton, made: None, copy: None };
    let Some(new) = wish.new else { return Ok(plan) };
    let skel = read_skeleton(layers, &plan.skeleton);
    let slot_file = skel.as_ref().ok().and_then(|s| slot_clip(layers, &slot, s));
    let foreign = || format!("\"{}\" is made for another character, so it can't play here. Pick one from the list.", clip_stem(new));
    if wish.skeleton.is_some_and(|s| !s.eq_ignore_ascii_case(&plan.skeleton)) {
        return Err(foreign().into());
    }
    let source = format!("{}_c", new.trim_end_matches("_c"));
    let adds = if let Some(name) = wish.embedded {
        plan.made = Some((source.clone(), name.to_string()));
        embedded_adds(o, &plan.skeleton, name)
    } else {
        let meta = anim::clip_meta(&game_clip(layers, &source)?)?;
        if skel.map_err(|_| "The game has no skeleton for this graph, so no clip can play here.")?.id() != meta.skeleton {
            return Err(foreign().into());
        }
        meta.additive
    };
    if slot_copy(wish.graph, slot_file.as_deref(), new, adds, wish.embedded.is_some())? {
        plan.copy = Some((format!("{}_c", placed_copy_name(wish.original, new)), (source, slot, plan.skeleton.clone())));
    }
    Ok(plan)
}

/// Whether the slot gets its own placed copy of `clip`. One that only adds motion is refused where a pose is needed.
fn slot_copy(graph: &str, slot_file: Option<&[u8]>, clip: &str, adds: bool, embedded: bool) -> Result<bool, Error> {
    if adds && is_menu(graph) && takes_only_poses(slot_file) {
        return Err(format!(
            "\"{}\" only adds motion on top of another animation, so it can't play here by itself. Pick one without the \"additive\" tag.",
            clip_stem(clip)
        )
        .into());
    }
    // Where a slot's own clip stands the hero is framed: what plays there gets a copy that stands the same.
    Ok(slot_file.is_some() && !adds && (embedded || is_menu(graph)))
}

/// Where a clip's copy for one slot goes: `<clip>__at_<slot clip>.vnmclip` beside the clip. A slot clip of another
/// folder keeps the folder's name, or two slots could share a copy.
pub fn placed_copy_name(orig: &str, n: &str) -> String {
    let (dir, _) = n.rsplit_once('/').unwrap_or_default();
    let (of, _) = orig.rsplit_once('/').unwrap_or_default();
    let folder = if of.eq_ignore_ascii_case(dir) { String::new() } else { format!("{}_", of.rsplit('/').next().unwrap_or(of)) };
    format!("{dir}/{}__at_{folder}{}.vnmclip", clip_stem(n), clip_stem(orig))
}

/// What a slot that is to play `clip` names: the copy placed for it, else the clip itself.
fn copy_or_clip(placed: &Placed, slot: &str, clip: &str) -> String {
    let copy = placed_copy_name(slot, clip);
    if placed.contains_key(&format!("{copy}_c")) {
        copy
    } else {
        clip.trim_end_matches("_c").to_owned()
    }
}

/// The graph file `original` with the user's swaps and loop choices; `None` when there are none.
pub fn rebuild(original: &[u8], swaps: &BTreeMap<String, String>, loops: &BTreeMap<usize, bool>, placed: &Placed) -> Result<Option<Vec<u8>>, Error> {
    if swaps.is_empty() && loops.is_empty() {
        return Ok(None);
    }
    let pairs: Vec<(String, String)> = swaps.iter().map(|(a, b)| (a.clone(), copy_or_clip(placed, a, b))).collect();
    let mut bytes = anim::swap_clips(original, &pairs)?;
    for (&slot, &on) in loops {
        bytes = anim::set_slot_looping(&bytes, slot, on)?;
    }
    Ok(Some(bytes))
}

/// A loop choice goes to every slot that loops with this one; the game's own value drops them all.
pub fn choose_loop(loops: &mut BTreeMap<usize, bool>, game: &GraphSlot, on: Option<bool>) {
    for &s in std::iter::once(&game.index).chain(&game.linked) {
        match on.filter(|v| *v != game.looping) {
            Some(v) => loops.insert(s, v),
            None => loops.remove(&s),
        };
    }
}

/// What nothing plays any more.
#[derive(Debug, Default, PartialEq)]
pub struct Unused {
    /// Placed copies.
    pub copies: Vec<String>,
    /// Clips made of old-format animations: their files.
    pub clips: Vec<String>,
    /// Those of them that no copy is made of either.
    pub converted: Vec<String>,
}

/// Placed copies no graph plays, and converted clips nothing plays or softened. `swaps`: slot and clip, of every graph.
pub fn unused<'a>(
    swaps: impl Iterator<Item = (&'a String, &'a String)>,
    placed: &Placed,
    converted: &BTreeMap<String, String>,
    soft: &BTreeSet<String>,
) -> Unused {
    let played: BTreeSet<String> = swaps.map(|(slot, clip)| copy_or_clip(placed, slot, clip) + "_c").collect();
    let clips: Vec<String> = converted.keys().filter(|k| !played.contains(*k) && !soft.contains(*k)).cloned().collect();
    let copied = |k: &String| placed.iter().any(|(copy, from)| played.contains(copy) && from.0 == *k);
    Unused {
        copies: placed.keys().filter(|k| !played.contains(*k)).cloned().collect(),
        converted: clips.iter().filter(|k| !copied(k)).cloned().collect(),
        clips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_that_only_adds_is_not_placed_as_a_pose() {
        let menu = format!("models/{}.vnmgraph", dl_data::newest().paths.animation.menu_graph);
        let game = "models/heroes/x/x.vnmgraph";
        let own: Option<&[u8]> = Some(b"not a clip");
        for embedded in [true, false] {
            assert!(slot_copy(&menu, own, "a/b_add.vnmclip_c", true, embedded).unwrap_err().to_string().starts_with("\"b_add\" only adds"));
            assert_eq!(slot_copy(game, own, "b", true, embedded), Ok(false));
            assert_eq!(slot_copy(&menu, own, "b", false, embedded), Ok(true));
        }
        assert_eq!(slot_copy(game, own, "b", false, true), Ok(true));
        assert_eq!(slot_copy(game, own, "b", false, false), Ok(false));
    }

    #[test]
    fn a_loop_choice_goes_to_the_linked_slots_and_back_leaves_nothing() {
        let game = GraphSlot { index: 0, clip: String::new(), used_by: vec![], looping: true, linked: vec![1] };
        let mut loops = BTreeMap::from([(4, false)]);
        choose_loop(&mut loops, &game, Some(false));
        assert_eq!(loops, [(0, false), (1, false), (4, false)].into());
        choose_loop(&mut loops, &game, Some(true));
        assert_eq!(loops, [(4, false)].into());
        choose_loop(&mut loops, &game, Some(false));
        choose_loop(&mut loops, &game, None);
        assert_eq!(loops, [(4, false)].into());
    }

    #[test]
    fn only_what_nothing_plays_goes() {
        let s = |x: &str| x.to_string();
        let copy = |slot: &str, clip: &str| placed_copy_name(slot, clip) + "_c";
        let from = |clip: &str| (format!("{clip}_c"), s("m/slot.vnmclip_c"), s("m/a.vnmskel"));
        let placed: Placed = [("m/one.vnmclip", "m/a.vnmclip"), ("m/two.vnmclip", "m/b.vnmclip")].map(|(slot, clip)| (copy(slot, clip), from(clip))).into();
        let converted: BTreeMap<String, String> = ["a", "b", "c", "d", "e"].map(|n| (format!("m/{n}.vnmclip_c"), s(n))).into();
        let soft = [s("m/d.vnmclip_c")].into();
        // A copy of `a` and the clip `e` itself play; `d` is softened.
        let swaps = BTreeMap::from([(s("m/one.vnmclip"), s("m/a.vnmclip")), (s("m/three.vnmclip"), s("m/e.vnmclip"))]);
        let gone = unused(swaps.iter(), &placed, &converted, &soft);
        assert_eq!(gone.copies, [copy("m/two.vnmclip", "m/b.vnmclip")]);
        assert_eq!(gone.clips, ["m/a.vnmclip_c", "m/b.vnmclip_c", "m/c.vnmclip_c"]);
        // The copy is still made of `a`.
        assert_eq!(gone.converted, ["m/b.vnmclip_c", "m/c.vnmclip_c"]);
        assert_eq!(unused(swaps.iter(), &Placed::new(), &BTreeMap::new(), &soft), Unused::default());
    }
}
