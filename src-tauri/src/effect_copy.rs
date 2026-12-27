//! Effect files of the mod's own: copies of an emitter that only one effect starts, so changing it changes no other.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dl_effect_edit::{compiled, entry, At, Branch, CopyPlan, End, Field, Files, Host, On, Op, PointFix, Refusal, Session, Step};
use dl_workspace::Blob;
use s2_particle::ParticleFile;
use s2_vpk::Origin;
use serde::Serialize;
use tauri::State;

use super::effect_edit::{moment, put_all, refuse, starts, Moment, No, Now, Put, OWN};
use super::particle_edit::MEANWHILE;
use super::particle_edit::{without_look, Look, Own, Under, VfxEdit};
use super::{ability_data, backups, change, effect_pieces, held, view_of, AppState, Edits, Layers, View};

/// In the folder of the mod: the copies that an ability starts, each below the ability's name.
pub(super) const BY_ABILITY: &str = "by_ability";
/// In the folder of the mod: the effects a creator began from nothing. Nothing starts them until they are put somewhere.
pub(super) const MADE: &str = "made";
const NOT_COPIED: &str = "The emitter was not copied.";
const NOT_ADDED: &str = "The emitter was not added.";
const NOT_TWICE: &str = "The emitter was not duplicated.";

/// The files of the children of an effect, by position.
fn children(bytes: &[u8]) -> Vec<(usize, String)> {
    let file = ParticleFile::read(bytes).and_then(|mut f| f.upgrade().map(|_| f));
    let named = |f: ParticleFile| f.system().children().iter().filter_map(|c| Some((c.index, compiled(c.name().filter(|n| !n.is_empty())?)))).collect();
    file.map_or(Vec::new(), named)
}

/// Every effect of the mod with the files it starts, a hidden one too. None of the game starts one of the mod's own.
pub(super) fn of_the_mod(view: &View, edits: &Edits) -> Vec<(String, BTreeSet<String>)> {
    let layers = view.layers();
    let of_mod = layers.entries().filter(|(o, _)| matches!(o, Origin::Mod) && !layers.opened_game()).map(|(_, e)| e.path().to_owned());
    let all: BTreeSet<String> = of_mod.chain(view.edits().into_keys()).filter(|p| p.ends_with(".vpcf_c")).collect();
    let started = |p: &String| -> BTreeSet<String> {
        let file = without_look(view, p, edits.vfx_edits.get(p)).ok().and_then(|b| ParticleFile::read(&b).ok());
        file.map_or(BTreeSet::new(), |f| f.system().references().iter().filter(|r| r.extension() == Some("vpcf")).map(|r| compiled(r.name)).collect())
    };
    all.into_iter().map(|p| (p.clone(), started(&p))).collect()
}

/// The copies among the edits that no effect of the mod and no ability starts any more. What a creator began from nothing
/// stays, with what that starts.
pub fn left_over(layers: &Arc<Layers>, edits: &Edits) -> BTreeSet<String> {
    let made: Vec<String> = edits.vfx_edits.keys().filter(|p| is_made(p)).cloned().collect();
    unstarted(layers, edits, made)
}

/// The mod's own effects among the edits that none of its effects, no ability and none of `kept` starts.
fn unstarted(layers: &Arc<Layers>, edits: &Edits, kept: Vec<String>) -> BTreeSet<String> {
    let mut left: BTreeSet<String> = edits.vfx_edits.keys().filter(|p| p.starts_with(OWN) && !layers.contains(p)).cloned().collect();
    if left.is_empty() {
        return left;
    }
    let all = of_the_mod(&view_of(layers.clone(), edits), edits);
    let named: Vec<String> = edits.data_edits.values().flat_map(|d| d.names.values()).flat_map(|f| f.values()).map(|n| compiled(&n.name)).collect();
    let mut next: Vec<&String> = all.iter().filter(|(p, _)| !left.contains(p)).flat_map(|(_, s)| s).chain(&named).chain(&kept).collect();
    while let Some(p) = next.pop() {
        if left.remove(p) {
            next.extend(all.iter().filter(|(x, _)| x == p).flat_map(|(_, s)| s));
        }
    }
    left
}

/// The edits without effects of the mod that nothing starts, and how many those were.
pub fn without_left_over(layers: &Arc<Layers>, edits: &Edits) -> (dl_workspace::Files, usize) {
    let (mut files, left) = (view_of(layers.clone(), edits).edits(), unstarted(layers, edits, Vec::new()));
    files.retain(|p, _| !left.contains(p));
    (files, left.len())
}

pub(super) fn plain(name: &str) -> String {
    let stem = name.rsplit('/').next().unwrap_or(name).split('.').next().unwrap_or_default();
    let words: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(60).collect();
    if words.trim_matches('_').is_empty() {
        "effect".into()
    } else {
        words
    }
}

/// The folder of the mod's own effects that `path` is in, below that of the mod.
fn part_of(path: &str) -> Option<&str> {
    path.strip_prefix(OWN)?.split('/').nth(1)
}

/// Whether a creator began the effect at `path` from nothing.
pub(super) fn is_made(path: &str) -> bool {
    part_of(path) == Some(MADE)
}

/// The mod's own folder. Its number keeps two mods of the same name apart.
pub(super) fn folder(state: &AppState, view: &View) -> String {
    let layers = view.layers();
    let opened = backups::opened_path(state, layers);
    let file = opened.file_name().unwrap_or_default().to_string_lossy();
    let name = if layers.opened_game() { "mod".into() } else { plain(file.trim_end_matches(".vpk").trim_end_matches("_dir")) };
    let of = |p: &str| Some(p.strip_prefix(OWN)?.split_once('/')?.0.to_owned());
    let used = view.edits().keys().find_map(|p| of(p));
    let packed = || layers.entries().filter(|(o, _)| matches!(o, Origin::Mod)).find_map(|(_, e)| of(e.path()).filter(|f| f.starts_with(&format!("{name}_"))));
    used.or_else(packed).unwrap_or_else(|| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let number = dl_workspace::BlobStore::name(format!("{}{now:?}{}", opened.display(), std::process::id()).as_bytes());
        format!("{name}_{}", number.get(..8).unwrap_or(&number))
    })
}

/// A path nobody has yet for a copy of `from` that `effect` starts.
pub(super) fn free_path(files: &Now, taken: &[Copied], folder: &str, effect: &str, from: &str) -> String {
    let base = format!("{OWN}{folder}/{}/{}", plain(effect), plain(from));
    let free = |p: &String| !files.has(p) && taken.iter().all(|t| t.path != *p);
    let first = Some(format!("{base}.vpcf_c")).into_iter();
    first.chain((2..).map(|n| format!("{base}_{n}.vpcf_c"))).find(free).unwrap_or_default()
}

/// A copy that is not in the mod yet, without its recolor.
pub(super) struct Copied {
    pub path: String,
    pub bytes: Blob,
}

impl Copied {
    fn new(path: &str, made: &VfxEdit) -> Copied {
        Copied { path: path.to_owned(), bytes: made.own.as_ref().map_or(&made.bytes, |o| &o.bytes).clone() }
    }
}

/// The files with copies that are not in the mod yet.
pub(super) struct With<'a>(pub &'a Now, pub &'a [Copied]);

impl Files for With<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let copy = self.1.iter().find(|c| c.path == path);
        copy.map_or_else(|| self.0.read(path), |c| Some(c.bytes.clone().into()))
    }
    fn has(&self, path: &str) -> bool {
        self.1.iter().any(|c| c.path == path) || self.0.has(path)
    }
}

/// The first sentence of a refusal says what was not done, the rest why.
fn reason(r: &Refusal) -> &str {
    r.said.split_once(". ").map_or(r.said.as_str(), |(_, why)| why)
}

/// `own` of the effect `path` with one step more, and what the creator should know about it.
pub(super) fn step(path: &str, own: Own, label: &str, ops: Vec<Op>, files: &dyn Files, lead: &str) -> Result<(Own, Vec<String>), Refusal> {
    let why = |r: Refusal| Refusal { said: format!("{lead} {}", reason(&r)), ..r };
    let session = Session::resume(path, own.start.clone(), own.bytes, starts(path), &own.changes).map_err(why)?;
    let plan = session.plan(label, ops, files).map_err(why)?;
    let notes = plan.notes().to_vec();
    Ok((Own { start: own.start, bytes: plan.bytes().clone(), changes: std::sync::Arc::new(plan.saved()) }, notes))
}

/// The effect of `now` with `own`, as a file of its own: its colours and what was changed stay with it.
fn copy_of(now: &Moment, own: Own, lead: &str) -> Result<VfxEdit, Refusal> {
    made_of(own, now.look(), lead)
}

pub(super) fn made_of(own: Own, look: Look, lead: &str) -> Result<VfxEdit, Refusal> {
    let under = Under { bytes: own.start.clone(), is_made: true };
    let made = VfxEdit::make(&under, Some(own), look).map_err(|e| refuse(lead, "Its recolor cannot be put on the copy. Undo the recolor first.", Some(e)))?;
    made.ok_or_else(|| refuse(lead, "It is empty.", None))
}

#[derive(Serialize)]
pub struct Made {
    /// The copy.
    pub path: String,
    /// What the creator should know about it.
    pub notes: Vec<String>,
}

/// Lets `root` start a copy of the emitter at `place`, its positions from `root` down. Shared emitters between are copied too.
#[tauri::command(async)]
pub fn effect_edit_own(root: String, place: Vec<usize>, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let not = |why: &str, detail| refuse(NOT_COPIED, why, detail);
    if place.is_empty() {
        return Err(not("The game starts this effect by its name, so a copy with another name would never play.", None).into());
    }
    let mut way = vec![(root.clone(), moment(&state, &root)?)];
    for i in &place {
        let above = way.last().map(|(_, m)| m.own().bytes).unwrap_or_default();
        let gone = || not("The effect is no longer as this page shows it. Open it again and repeat the change.", Some(format!("no child {i}")));
        let path = children(&above).into_iter().find(|(x, _)| x == i).map(|(_, p)| p).ok_or_else(gone)?;
        let now = moment(&state, &path).map_err(|e| Refusal { said: format!("{NOT_COPIED} {}", e.said), ..e })?;
        way.push((path, now));
    }
    let Some((_, first)) = way.first() else { return Err(not("Open it again.", None).into()) };
    let all = of_the_mod(first.files.view(), first.files.edits());
    // One of the mod's own that only the emitter above it starts.
    let alone = |i: usize| -> bool {
        let Some((path, _)) = way.get(i) else { return false };
        let by: Vec<&String> = all.iter().filter(|(_, s)| s.contains(path)).map(|(p, _)| p).collect();
        path.starts_with(OWN) && i.checked_sub(1).and_then(|a| way.get(a)).is_some_and(|(above, _)| by == [above])
    };
    if alone(place.len()) {
        return Err(not("Only this effect starts it already.", None).into());
    }
    let folder = folder(&state, first.files.view());
    let mut copies: Vec<Copied> = Vec::new();
    let mut puts = Vec::new();
    let mut to: Option<(String, String)> = None;
    for (i, (path, now)) in way.iter().enumerate().rev() {
        let mut own = now.own();
        if let Some((from, to)) = &to {
            // Every place where it starts the emitter: one left out would still play the shared one.
            let file = children(&own.bytes);
            let named = Session::resume(path, own.start.clone(), own.bytes.clone(), starts(path), &own.changes)?.doc().children;
            let ops = named.iter().filter(|c| file.iter().any(|(i, p)| *i == c.index && p == from)).map(|c| Op::repoint(c.index, &c.name, to)).collect();
            own = step(path, own, "make an emitter this effect's own", ops, &With(&now.files, &copies), NOT_COPIED)?.0;
        }
        if i == 0 || (i < place.len() && alone(i)) {
            puts.push(Put::of(path, now, Some(own))?);
            break;
        }
        let made = copy_of(now, own, NOT_COPIED)?;
        let new = free_path(&now.files, &copies, &folder, &root, path);
        copies.push(Copied::new(&new, &made));
        puts.push(Put::new(new.clone(), made));
        to = Some((path.clone(), new));
    }
    let changed = way.last().is_some_and(|(_, m)| m.edit.is_some());
    let path = copies.first().map(|c| c.path.clone()).unwrap_or_default();
    put_all(&state, first, NOT_COPIED, puts, None)?;
    let note = "What you had changed in this emitter before is in the copy, and still in the one the other effects start.";
    Ok(Made { path, notes: changed.then(|| note.to_owned()).into_iter().collect() })
}

/// Whether the copy at `path` was made for an ability, whose code knows its control points.
pub(super) fn is_of_ability(path: &str) -> bool {
    part_of(path) == Some(BY_ABILITY)
}

pub(super) const DATA_GOES_TOO: &str = "Only this ability plays the copy. Your mod now holds the game's whole ability data as it is today, because the new name stands there. After a game update, open your saved changes and pack the mod again, or it keeps the old ability data.";

/// Copies the effect that `ability` names in `field` into the mod and puts the copy's name there.
#[tauri::command(async)]
pub fn ability_effect_own(ability: String, field: String, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let not = |why: String| refuse(NOT_COPIED, &why, None);
    let (_, layers, edits) = state.now().map_err(not)?;
    let path = ability_data::current(&view_of(layers, &edits), &ability, &field).map_err(not)?;
    let now = moment(&state, &path).map_err(|e| Refusal { said: format!("{NOT_COPIED} {}", e.said), ..e })?;
    if path.starts_with(OWN) {
        return Err(refuse(NOT_COPIED, "It is a copy of this mod already.", None).into());
    }
    let made = copy_of(&now, now.own(), NOT_COPIED)?;
    let folder = format!("{}/{BY_ABILITY}", folder(&state, now.files.view()));
    let new = free_path(&now.files, &[], &folder, &ability, &path);
    let layers = now.files.view().layers().clone();
    let put = change(&state, now.of, |e| {
        if e.vfx_edits.contains_key(&new) || e.vfx_edits.get(&path).map(|x| &x.bytes) != now.edit.as_ref().map(|x| &x.bytes) {
            return Err(MEANWHILE.into());
        }
        e.vfx_edits.insert(new.clone(), made);
        ability_data::put(e, &layers, &ability, &field, Some(new.trim_end_matches("_c")))
    });
    put.map_err(not)?;
    Ok(Made { path: new, notes: vec![DATA_GOES_TOO.into()] })
}

/// The emitter `from` with all below it, to put below `path`. With `piece` it is one of that saved piece, whose files come too.
fn branch(state: &AppState, path: &str, from: &str, piece: Option<&str>) -> Result<(Moment, Branch, Vec<Copied>), Refusal> {
    let now = moment(state, path)?;
    let saved = piece.map_or(Ok(Vec::new()), |id| effect_pieces::files(state, id).map_err(|e| refuse(NOT_ADDED, &e, None)))?;
    let branch = Branch::read(from, &With(&now.files, &saved), NOT_ADDED)?;
    if branch.paths().any(|p| p == path) {
        let why = if from == path {
            "It is this emitter itself. Duplicate it instead."
        } else {
            "It starts this emitter itself. Pick one of the emitters it starts."
        };
        return Err(refuse(NOT_ADDED, why, None));
    }
    Ok((now, branch, saved))
}

/// What the sheet shows before a copy.
#[derive(Serialize)]
pub struct Before {
    #[serde(flatten)]
    plan: CopyPlan,
    /// Some of it is from a mod's file, not the game's nor made here.
    of_mod: bool,
}

/// Whether the opened mod brought any of these files itself.
pub(super) fn from_a_mod<'a>(view: &View, mut paths: impl Iterator<Item = &'a str>) -> bool {
    let layers = view.layers();
    !layers.opened_game() && paths.any(|p| !p.starts_with(OWN) && layers.top().get(p).is_some())
}

/// What copying the emitter `from` below `path` would bring and need. `root`: the effect `path` plays in; `above`: what
/// starts `from` where it comes from; `higher`: what starts that, and so on.
#[tauri::command(async)]
pub fn effect_edit_borrow_plan(
    path: String,
    from: String,
    root: Option<String>,
    above: Option<String>,
    higher: Option<Vec<String>>,
    piece: Option<String>,
    state: State<AppState>,
) -> Result<Before, Refusal> {
    let (now, branch, saved) = branch(&state, &path, &from, piece.as_deref())?;
    let host = Host { path: &path, root: root.as_deref().unwrap_or(&path) };
    let above: Vec<String> = above.into_iter().flat_map(|a| std::iter::once(a).chain(higher.clone().unwrap_or_default())).collect();
    let plan = branch.plan(&host, &above, &With(&now.files, &saved), NOT_ADDED)?;
    let of_mod = match &piece {
        Some(id) => effect_pieces::is_of_a_mod(&state, id),
        None => from_a_mod(now.files.view(), branch.paths()),
    };
    Ok(Before { plan, of_mod })
}

/// Copies the emitter `from` with all below it into the mod and lets `path` start the copy, as `above` starts it; `at_end`
/// says otherwise whether that is only at the end. `end` is the first change of the copy.
#[tauri::command(async)]
#[expect(clippy::too_many_arguments, reason = "each is a field the page sends")]
pub fn effect_edit_borrow(
    path: String,
    from: String,
    above: Option<String>,
    points: Option<Vec<PointFix>>,
    at_end: Option<bool>,
    end: Option<End>,
    piece: Option<String>,
    state: State<AppState>,
) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let (now, branch, saved) = branch(&state, &path, &from, piece.as_deref())?;
    let folder = folder(&state, now.files.view());
    let mut copies: Vec<Copied> = Vec::new();
    for p in branch.paths() {
        let new = free_path(&now.files, &copies, &folder, &path, p);
        copies.push(Copied { path: new, bytes: Blob::default() });
    }
    let names: BTreeMap<String, String> = branch.paths().map(str::to_owned).zip(copies.iter().map(|c| c.path.clone())).collect();
    let files = branch.copies(&names, &points.unwrap_or_default(), &path, &With(&now.files, &saved), NOT_ADDED)?;
    let mut own_files = Vec::new();
    for ((copy, from), (_, bytes)) in copies.iter_mut().zip(branch.paths()).zip(files) {
        copy.bytes = bytes.clone();
        let look = now.files.edits().vfx_edits.get(from).map(|e| e.look.clone()).unwrap_or_default();
        own_files.push((Own::none(bytes), look));
    }
    let new = copies.first().map(|c| c.path.clone()).unwrap_or_default();
    if let (Some(end), Some((own, _))) = (end, own_files.first_mut()) {
        let op = end.op().map_err(|e| refuse(NOT_ADDED, "It cannot be given an end.", Some(e)))?;
        *own = step(&new, own.clone(), "end it", vec![op], &With(&now.files, &copies), NOT_ADDED)?.0;
    }
    let mut puts = Vec::new();
    for (copy, (own, look)) in copies.iter_mut().zip(own_files) {
        copy.bytes = own.bytes.clone();
        puts.push(Put::new(copy.path.clone(), made_of(own, look, NOT_ADDED)?));
    }
    let own = now.own();
    let index = ParticleFile::read(&own.bytes).map_or(0, |f| f.system().children().len());
    let name = new.trim_end_matches("_c").to_owned();
    let set = |field: &str, value| Op::Set { at: At { on: On::Child { index, name: name.clone() }, path: vec![Step::Field(field.into())] }, value };
    let mut ops = vec![Op::AddChild { index, name: name.clone() }];
    let (delay, end_cap) = above.and_then(|a| entry(&now.files.read(&a)?, &from)).unwrap_or_default();
    if delay != 0.0 {
        ops.push(set("m_flDelay", Field::Float { value: delay }));
    }
    if at_end.unwrap_or(end_cap) {
        ops.push(set("m_bEndCap", Field::Bool { on: true }));
    }
    let (own, notes) = step(&path, own, "add an emitter", ops, &With(&now.files, &copies), NOT_ADDED)?;
    puts.push(Put::of(&path, &now, Some(own))?);
    put_all(&state, &now, NOT_ADDED, puts, None)?;
    Ok(Made { path: new, notes })
}

/// Duplicates an emitter with a file of its own. Where that cannot be both share one, and `path` in the answer is empty.
#[tauri::command(async)]
pub fn effect_edit_duplicate(path: String, target: On, state: State<AppState>) -> Result<Made, No> {
    let _open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let On::Child { index, name } = &target else { return Err(refuse(NOT_TWICE, "It is no emitter.", None).into()) };
    let twice = Op::Duplicate { target: target.clone() };
    let label = "duplicate an emitter";
    let with_file = || -> Result<(Vec<Put>, Made), Refusal> {
        let other = moment(&state, &compiled(name))?;
        let made = copy_of(&other, other.own(), NOT_TWICE)?;
        let new = free_path(&now.files, &[], &folder(&state, now.files.view()), &path, name);
        let copies = [Copied::new(&new, &made)];
        let ops = vec![twice.clone(), Op::repoint(index + 1, name, &new)];
        let (own, notes) = step(&path, now.own(), label, ops, &With(&now.files, &copies), NOT_TWICE)?;
        Ok((vec![Put::new(new.clone(), made), Put::of(&path, &now, Some(own))?], Made { path: new, notes }))
    };
    let (puts, made) = match with_file() {
        Ok(both) => both,
        Err(why) => {
            let (own, mut notes) = step(&path, now.own(), label, vec![twice.clone()], &now.files, NOT_TWICE)?;
            notes.push(format!("Both start the same file, so what you change in one changes the other. A file of its own could not be made. {}", reason(&why)));
            (vec![Put::of(&path, &now, Some(own))?], Made { path: String::new(), notes })
        }
    };
    put_all(&state, &now, NOT_TWICE, puts, None)?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, paths, Files};
    use crate::held;
    use crate::particle_edit::Own;

    const HAT: &str = "particles/hat.vpcf_c";
    const MID: &str = "particles/mid.vpcf_c";
    const SPARK: &str = "particles/spark.vpcf_c";

    fn starting(color: i64, children: &[&str]) -> Vec<u8> {
        let mut f = s2_particle::ParticleFile::read(&effect([color, 0, 0])).unwrap();
        f.upgrade().unwrap();
        for c in children {
            f.add_child(9, c.trim_end_matches("_c")).unwrap();
        }
        f.write().unwrap()
    }

    /// The hat starts mid, which starts spark twice; others start both too.
    fn start() -> (Files, Harness, std::path::PathBuf) {
        let f = Files::new();
        let game = [
            (HAT, starting(1, &[MID])),
            (MID, starting(2, &[SPARK, SPARK])),
            (SPARK, starting(3, &[])),
            ("particles/other.vpcf_c", starting(4, &[MID, SPARK])),
        ];
        f.game(game.into_iter().map(|(p, b)| (p.to_owned(), b)).collect());
        let (h, own) = (Harness::new(), f.a_mod("one-hat_dir.vpk"));
        open(&h, &f, &own);
        (f, h, own)
    }

    fn own(h: &Harness, place: &[usize]) -> Reply {
        edit(h, "effect_edit_own", json!({ "root": HAT, "place": place }))
    }

    fn most(h: &Harness, path: &str, value: i64) -> Reply {
        let ops = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": value } }]);
        edit(h, "effect_edit_apply", json!({ "path": path, "label": "most", "ops": ops }))
    }

    fn doc(h: &Harness, path: &str) -> Value {
        h.call("effect_edit_open", json!({ "path": path })).ok().clone()
    }

    fn starts(h: &Harness, path: &str) -> Vec<String> {
        doc(h, path)["children"].as_array().unwrap().iter().map(|c| format!("{}_c", c["name"].as_str().unwrap())).collect()
    }

    fn edited(h: &Harness) -> Vec<String> {
        h.state().edits().vfx_edits.keys().cloned().collect()
    }

    fn said(r: Reply) -> String {
        let Reply::Err(e) = r else { panic!("it was taken") };
        e["said"].as_str().unwrap().to_owned()
    }

    #[test]
    fn an_emitter_of_its_own_changes_no_other_effect() {
        let (f, h, file) = start();
        let made = own(&h, &[0, 1]).ok().clone();
        let spark = made["path"].as_str().unwrap().to_owned();
        assert_eq!(made["notes"], json!([]));
        assert!(spark.starts_with("particles/deadforge/one_hat_") && spark.ends_with("/hat/spark.vpcf_c"), "{spark}");
        let mid = starts(&h, HAT).remove(0);
        assert!(mid.ends_with("/hat/mid.vpcf_c"));
        assert_eq!(starts(&h, &mid), [spark.clone(), spark.clone()]);
        assert_eq!(edited(&h), [mid.clone(), spark.clone(), HAT.to_owned()], "the others are as they were");
        // The copy is edited like every effect, and stays when that is taken back.
        most(&h, &spark, 24).ok();
        assert_eq!((doc(&h, &spark)["changes"].as_array().unwrap().len(), &doc(&h, &spark)["other_start"]), (1, &json!(false)));
        let before = h.state().edits().vfx_edits[&spark].bytes.clone();
        h.call("edits_save", json!({ "replace": true })).ok();
        let h = Harness::new();
        open(&h, &f, &file);
        h.call("edits_load", json!({})).ok();
        assert_eq!(h.state().edits().vfx_edits[&spark].bytes, before);
        assert_eq!((doc(&h, &spark)["changes"].as_array().unwrap().len(), &doc(&h, &spark)["other_start"]), (1, &json!(false)));
        edit(&h, "effect_edit_revert", json!({ "path": spark })).ok();
        assert_eq!((doc(&h, &spark)["changes"].clone(), edited(&h).len()), (json!([]), 3));
        // Only this effect starts them now.
        assert_eq!(said(own(&h, &[0, 0])), "The emitter was not copied. Only this effect starts it already.");
        let out = f.0.join("out_dir.vpk");
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok().clone();
        assert_eq!((&r["left_out"], paths(&out).len()), (&Value::Null, 3));
    }

    #[test]
    fn copying_is_one_step_and_goes_with_its_parent() {
        let (_f, h, _) = start();
        most(&h, SPARK, 9).ok();
        let one = h.state().edits();
        let made = own(&h, &[0, 0]).ok().clone();
        assert_eq!(made["notes"].as_array().unwrap().len(), 1);
        let spark = made["path"].as_str().unwrap().to_owned();
        assert_eq!(doc(&h, &spark)["changes"].as_array().unwrap().len(), 1, "what was changed came along");
        h.call("undo", json!({})).ok();
        assert!(h.state().edits().same_as(&one));
        h.call("redo", json!({})).ok();
        assert_eq!(edited(&h).len(), 4);
        edit(&h, "effect_edit_revert", json!({ "path": HAT, "drop": true })).ok();
        assert_eq!(edited(&h), [SPARK]);
        h.call("undo", json!({})).ok();
        assert_eq!(edited(&h).len(), 4);
    }

    #[test]
    fn an_effect_below_one_of_the_mods_own_needs_no_second_copy_of_that() {
        let (_f, h, _) = start();
        let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(edited(&h).len(), 2);
        let spark = own(&h, &[0, 0]).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!((starts(&h, HAT), starts(&h, &mid)), (vec![mid.clone()], vec![spark.clone(), spark]));
        assert_eq!(edited(&h).len(), 3);
    }

    #[test]
    fn what_cannot_be_copied_is_refused_and_changes_nothing() {
        let (_f, h, _) = start();
        assert_eq!(said(own(&h, &[])), "The emitter was not copied. The game starts this effect by its name, so a copy with another name would never play.");
        assert!(said(own(&h, &[4])).starts_with("The emitter was not copied. The effect is no longer as this page shows it."));
        let borrow = |path: &str, from: &str| edit(&h, "effect_edit_borrow", json!({ "path": path, "from": from }));
        assert_eq!(said(borrow(SPARK, HAT)), "The emitter was not added. It starts this emitter itself. Pick one of the emitters it starts.");
        assert_eq!(said(borrow(SPARK, SPARK)), "The emitter was not added. It is this emitter itself. Duplicate it instead.");
        assert_eq!(said(borrow(SPARK, "particles/gone.vpcf_c")), "The emitter was not added. Neither the game nor your mod has it.");
        assert_eq!(edited(&h).len(), 0);
    }

    #[test]
    fn an_emitter_of_another_effect_is_added_as_a_copy() {
        let (_f, h, _) = start();
        let made = edit(&h, "effect_edit_borrow", json!({ "path": HAT, "from": SPARK })).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(starts(&h, HAT), [MID.to_owned(), made.clone()]);
        assert_eq!(doc(&h, HAT)["changes"][0]["index"], 1);
        // Again: another name.
        let second = edit(&h, "effect_edit_borrow", json!({ "path": HAT, "from": SPARK })).ok()["path"].as_str().unwrap().to_owned();
        assert!(second.ends_with("/spark_2.vpcf_c"), "{second}");
        let ops = json!([{ "op": "remove", "target": { "on": "child", "index": 1, "name": made.trim_end_matches("_c") } }]);
        edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "remove", "ops": ops })).ok();
        assert_eq!(edited(&h), [second, HAT.to_owned()], "a copy nothing starts goes too");
    }

    #[test]
    fn an_emitter_is_taken_with_all_below_it_in_one_step() {
        let (f, h, file) = start();
        most(&h, SPARK, 9).ok();
        let before = h.state().edits();
        let args = json!({ "path": HAT, "from": "particles/other.vpcf_c", "root": HAT });
        let plan = h.call("effect_edit_borrow_plan", args).ok().clone();
        assert_eq!((&plan["files"], &plan["of_mod"]), (&json!(["particles/other.vpcf_c", MID, SPARK]), &json!(false)));
        let made =
            edit(&h, "effect_edit_borrow", json!({ "path": HAT, "from": "particles/other.vpcf_c", "points": [] })).ok()["path"].as_str().unwrap().to_owned();
        let (mid, spark) = (starts(&h, &made)[0].clone(), starts(&h, &made)[1].clone());
        assert!(mid.starts_with("particles/deadforge/") && spark.starts_with("particles/deadforge/"));
        assert_eq!((starts(&h, HAT), starts(&h, &mid)), (vec![MID.to_owned(), made.clone()], vec![spark.clone(), spark.clone()]));
        // What was changed in it is part of the copy.
        let most =
            |p: &str| s2_particle::ParticleFile::read(&h.state().edits().vfx_edits[p].bytes).unwrap().system().get("m_nMaxParticles").and_then(|n| n.as_i64());
        assert_eq!((most(&spark), doc(&h, &spark)["changes"].clone()), (Some(9), json!([])));
        h.call("undo", json!({})).ok();
        assert!(h.state().edits().same_as(&before));
        h.call("redo", json!({})).ok();
        let all = edited(&h);
        assert_eq!(all.len(), 5);
        h.call("edits_save", json!({ "replace": true })).ok();
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok();
        assert_eq!(paths(&out).into_iter().collect::<std::collections::BTreeSet<_>>(), all.iter().cloned().collect());
        let h = Harness::new();
        open(&h, &f, &file);
        h.call("edits_load", json!({})).ok();
        assert_eq!((edited(&h), starts(&h, &mid)), (all, vec![spark.clone(), spark]));
    }

    #[test]
    fn a_taken_emitter_starts_when_it_did_and_keeps_its_look() {
        let f = Files::new();
        let mut other = s2_particle::ParticleFile::read(&starting(4, &[SPARK])).unwrap();
        let mut c = other.child_mut(0).unwrap();
        c.set("m_flDelay", &s2_particle::typed::Value::Float(0.25)).unwrap();
        c.set("m_bEndCap", &s2_particle::typed::Value::Bool(true)).unwrap();
        f.game(vec![(HAT.into(), starting(1, &[])), (SPARK.into(), starting(3, &[])), ("particles/other.vpcf_c".into(), other.write().unwrap())]);
        let (h, own) = (Harness::new(), f.a_mod("one-hat_dir.vpk"));
        open(&h, &f, &own);
        let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
        edit(&h, "vfx_apply", json!({ "paths": [SPARK], "recolor": recolor })).ok();
        let fixed = json!([{ "point": 4, "fix": "fixed", "value": [250.0, 0.0, 0.0] }]);
        let args = json!({ "path": HAT, "from": SPARK, "above": "particles/other.vpcf_c", "points": fixed });
        // An end is a change of the copy: listed, undone alone, and no reason to ask before the copy goes.
        let mut ended = args.clone();
        ended["end"] = json!({ "seconds": 0.8, "way": "fade" });
        let copy = edit(&h, "effect_edit_borrow", ended).ok()["path"].as_str().unwrap().to_owned();
        let made = doc(&h, &copy);
        assert_eq!((made["changes"].as_array().unwrap().len(), &made["changes"][0]["part_class"]), (1, &json!("C_OP_StopAfterCPDuration")));
        assert_eq!(made["lists"][0]["parts"].as_array().unwrap().len(), 2);
        edit(&h, "effect_edit_revert", json!({ "path": copy })).ok();
        assert_eq!(doc(&h, &copy)["lists"][0]["parts"].as_array().unwrap().len(), 1);
        h.call("undo", json!({})).ok();
        edit(&h, "effect_edit_revert", json!({ "path": HAT })).ok();
        assert_eq!(edited(&h), [SPARK]);
        h.call("undo", json!({})).ok();
        h.call("undo", json!({})).ok();
        assert_eq!(edited(&h), [SPARK]);
        let mut soon = args.clone();
        soon["atEnd"] = false.into();
        edit(&h, "effect_edit_borrow", soon).ok();
        assert_eq!(doc(&h, HAT)["children"][0]["end_cap"], false);
        h.call("undo", json!({})).ok();
        let made = edit(&h, "effect_edit_borrow", args).ok()["path"].as_str().unwrap().to_owned();
        let child = doc(&h, HAT)["children"][0].clone();
        assert_eq!((&child["delay"], &child["end_cap"]), (&json!(0.25), &json!(true)));
        let made = doc(&h, &made);
        assert_eq!((&made["recolored"], &made["changes"]), (&json!(true), &json!([])));
        assert_eq!(made["lists"][0]["parts"][0]["class"], "C_OP_SetSingleControlPointPosition");
        // Its colour is still at the emitter it was made from, so nothing is lost with the copy.
        edit(&h, "effect_edit_revert", json!({ "path": HAT })).ok();
        assert_eq!(edited(&h), [SPARK]);
        h.call("undo", json!({})).ok();
        edit(&h, "vfx_revert", json!({ "paths": [SPARK] })).ok();
        let Reply::Err(no) = edit(&h, "effect_edit_revert", json!({ "path": HAT })) else { panic!("the last of a colour went") };
        assert_eq!((&no["drops"][0]["changes"], &no["drops"][0]["look"]), (&json!(0), &json!(true)));
    }

    #[test]
    fn a_copy_that_two_effects_start_is_copied_again() {
        let (_f, h, _) = start();
        let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        let repoint = |to: &str| json!([{ "op": "set", "at": { "on": "child", "index": 0, "name": MID.trim_end_matches("_c"), "path": ["m_ChildRef"] }, "value": { "kind": "file", "name": to.trim_end_matches("_c") } }]);
        edit(&h, "effect_edit_apply", json!({ "path": "particles/other.vpcf_c", "label": "use it", "ops": repoint(&mid) })).ok();
        assert_eq!(starts(&h, "particles/other.vpcf_c")[0], mid);
        let second = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        assert!(second != mid && starts(&h, HAT) == [second]);
        assert_eq!(starts(&h, "particles/other.vpcf_c")[0], mid, "the other goes on with the first");
    }

    #[test]
    fn copies_of_one_step_have_different_names() {
        let f = Files::new();
        let (a, b) = ("particles/a/x.vpcf_c", "particles/b/x.vpcf_c");
        f.game(vec![(HAT.into(), starting(1, &[a])), (a.into(), starting(2, &[b])), (b.into(), starting(3, &[]))]);
        let (h, file) = (Harness::new(), f.a_mod("one-hat_dir.vpk"));
        open(&h, &f, &file);
        let deep = own(&h, &[0, 0]).ok()["path"].as_str().unwrap().to_owned();
        let up = starts(&h, HAT).remove(0);
        assert!(deep.ends_with("/hat/x.vpcf_c") && up.ends_with("/hat/x_2.vpcf_c") && starts(&h, &up) == [deep]);
    }

    #[test]
    fn a_copy_nothing_started_before_is_left_alone() {
        let (_f, h, _) = start();
        let left = "particles/deadforge/x/y/z.vpcf_c";
        held(&h.state().store).vfx_edits.insert(left.into(), Own::none(starting(8, &[]).into()).alone());
        most(&h, HAT, 5).ok();
        assert_eq!(edited(&h), [left, HAT]);
    }

    #[test]
    fn a_duplicated_emitter_has_a_file_of_its_own() {
        let (_f, h, _) = start();
        let twice = |path: &str, index: usize, name: &str| {
            let target = json!({ "on": "child", "index": index, "name": name.trim_end_matches("_c") });
            edit(&h, "effect_edit_duplicate", json!({ "path": path, "target": target }))
        };
        most(&h, MID, 7).ok();
        let made = twice(HAT, 0, MID).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(starts(&h, HAT), [MID.to_owned(), made.clone()]);
        assert_eq!(doc(&h, &made)["changes"].as_array().unwrap().len(), 1, "what was changed came along");
        let first = h.state().edits().vfx_edits[MID].bytes.clone();
        most(&h, &made, 24).ok();
        assert_eq!(h.state().edits().vfx_edits[MID].bytes, first, "the first one is as it was");
        // The copy again, and one step takes back both the line and the file.
        let second = twice(HAT, 1, &made).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!((starts(&h, HAT).len(), edited(&h).len()), (3, 4));
        h.call("undo", json!({})).ok();
        assert!(!edited(&h).contains(&second) && edited(&h).len() == 3);
        assert!(said(twice(HAT, 5, MID)).starts_with("The emitter was not duplicated. The effect is no longer as this page shows it."));
    }

    #[test]
    fn a_duplicate_that_can_have_no_file_shares_it_and_says_so() {
        let f = Files::new();
        let mut hat = s2_particle::ParticleFile::read(&starting(1, &[SPARK])).unwrap();
        hat.add_child(9, "particles/gone.vpcf").unwrap();
        f.game(vec![(HAT.into(), hat.write().unwrap()), (SPARK.into(), starting(3, &[]))]);
        let (h, own) = (Harness::new(), f.a_mod("one-hat_dir.vpk"));
        open(&h, &f, &own);
        let target = json!({ "on": "child", "index": 1, "name": "particles/gone.vpcf" });
        assert!(said(edit(&h, "effect_edit_duplicate", json!({ "path": HAT, "target": target }))).contains("The effect would need “particles/gone.vpcf”"));
        // One that is off may be missing.
        let off = json!([{ "op": "turn", "target": target, "enabled": false }]);
        edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "off", "ops": off })).ok();
        let r = edit(&h, "effect_edit_duplicate", json!({ "path": HAT, "target": target })).ok().clone();
        assert_eq!(r["path"], "");
        let note =
            "Both start the same file, so what you change in one changes the other. A file of its own could not be made. Neither the game nor your mod has it.";
        assert_eq!(r["notes"].as_array().unwrap().last().unwrap(), note);
        assert_eq!(starts(&h, HAT), [SPARK, "particles/gone.vpcf_c", "particles/gone.vpcf_c"]);
    }

    fn hide(h: &Harness, path: &str) {
        edit(h, "vfx_hide", json!({ "paths": [path] })).ok();
    }

    /// Children of the edits that are nowhere.
    fn nowhere(h: &Harness) -> Vec<String> {
        let (e, view) = (h.state().edits(), crate::view(&h.state()).unwrap());
        let own = e.vfx_edits.values().flat_map(|x| [Some(&x.bytes), x.own.as_ref().map(|o| &o.bytes)]).flatten();
        own.flat_map(|b| super::children(b)).map(|(_, p)| p).filter(|p| !view.contains(p)).collect()
    }

    #[test]
    fn copies_in_a_hidden_effect_stay() {
        let mid = json!({ "on": "child", "index": 0, "name": MID.trim_end_matches("_c") });
        for (what, args) in [
            ("effect_edit_own", json!({ "root": HAT, "place": [0] })),
            ("effect_edit_duplicate", json!({ "path": HAT, "target": mid })),
            ("effect_edit_borrow", json!({ "path": HAT, "from": SPARK })),
        ] {
            let (f, h, _) = start();
            hide(&h, HAT);
            let made = edit(&h, what, args).ok()["path"].as_str().unwrap().to_owned();
            assert_eq!(edited(&h), [made.clone(), HAT.to_owned()], "{what}");
            most(&h, HAT, 5).ok();
            edit(&h, "vfx_revert", json!({ "paths": [HAT] })).ok();
            assert!(starts(&h, HAT).contains(&made) && nowhere(&h).is_empty(), "{what}");
            hide(&h, HAT);
            let out = f.0.join("out_dir.vpk");
            let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok().clone();
            let packed: std::collections::BTreeSet<String> = paths(&out).into_iter().collect();
            assert_eq!((&r["left_out"], packed), (&Value::Null, [made, HAT.to_owned()].into()), "{what}");
        }
    }

    #[test]
    fn below_an_edited_copy_of_a_hidden_effect_that_copy_goes_on() {
        let (_f, h, _) = start();
        let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        most(&h, &mid, 5).ok();
        hide(&h, HAT);
        let spark = own(&h, &[0, 0]).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(edited(&h), [mid.clone(), spark.clone(), HAT.to_owned()]);
        assert_eq!((starts(&h, HAT), starts(&h, &mid)), (vec![mid.clone()], vec![spark.clone(), spark]));
        assert_eq!(doc(&h, &mid)["changes"].as_array().unwrap().iter().filter(|c| c["at"]["on"] == "system").count(), 1);
    }

    #[test]
    fn a_circle_through_a_hidden_effect_is_refused() {
        let (_f, h, _) = start();
        hide(&h, MID);
        let r = said(edit(&h, "effect_edit_borrow", json!({ "path": SPARK, "from": HAT })));
        assert!(r.starts_with("The emitter was not added. It starts this emitter itself."), "{r}");
    }

    type HeldEdit = (String, crate::Blob, crate::particle_edit::Look, Option<crate::Blob>, usize);
    fn held_by(h: &Harness) -> Vec<HeldEdit> {
        let own = |x: &crate::particle_edit::VfxEdit| (x.own.as_ref().map(|o| o.bytes.clone()), x.own.as_ref().map_or(0, |o| o.changes.len()));
        h.state().edits().vfx_edits.iter().map(|(p, x)| (p.clone(), x.bytes.clone(), x.look.clone(), own(x).0, own(x).1)).collect()
    }

    /// The recolor page lists a copy, shows its colours and changes them; the effects page lists it too.
    #[test]
    fn a_copy_is_listed_recolored_and_shown_again() {
        let (_f, h, _) = start();
        hide(&h, MID);
        let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        let list = h.call("vfx_list", json!({ "includeGame": true, "heroes": null })).ok().clone();
        let row = list["files"].as_array().unwrap().iter().find(|f| f["path"] == mid.as_str()).unwrap().clone();
        assert_eq!((&row["origin"], &row["only_edit"], &row["colors"], &row["error"]), (&json!("mod"), &json!(true), &json!(1), &Value::Null));
        let effects = h.call("effect_list", json!({})).ok().clone();
        assert_eq!((&effects["mod_files"], effects["game_files"].as_array().unwrap().len()), (&json!([mid]), 4));
        assert_eq!(effects["changed"], json!([HAT, MID]));
        assert!(h.call("effect_index", json!({})).ok()["files"].as_array().unwrap().iter().any(|f| f["path"] == mid.as_str()));
        assert_eq!(h.call("vfx_scan", json!({ "path": mid })).ok()[0]["rgb"], json!([2, 0, 0]));
        // Hidden as the one it was made from, and shown alone.
        assert_eq!(doc(&h, &mid)["hidden"], true);
        edit(&h, "vfx_revert", json!({ "paths": [mid] })).ok();
        assert_eq!((&doc(&h, &mid)["hidden"], &doc(&h, MID)["hidden"]), (&json!(false), &json!(true)));
        let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
        edit(&h, "vfx_apply", json!({ "paths": [mid], "recolor": recolor })).ok();
        let raw = |path: &str| -> Value { serde_json::from_str(h.call("vfx_raw", json!({ "path": path })).ok().as_str().unwrap()).unwrap() };
        let made = dl_vfx::scan_vpcf(&h.state().edits().vfx_edits[&mid].bytes).unwrap();
        assert_eq!((&raw(&mid)["m_ConstantColor"][2], made[0].rgb), (&json!(0.0), [0, 0, 200]));
        assert_eq!(h.call("vfx_scan", json!({ "path": mid })).ok()[0]["rgb"], json!([2, 0, 0]), "before the recolor");
        // The effect that starts it is shown with it, not with the game's.
        assert_eq!(format!("{}_c", raw(HAT)["m_Children"][0]["m_ChildRef"].as_str().unwrap()), mid);
    }

    #[test]
    fn a_changed_copy_goes_only_when_that_is_wanted() {
        let (f, h, file) = start();
        let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
        most(&h, &mid, 5).ok();
        let target = json!({ "on": "child", "index": 0, "name": mid.trim_end_matches("_c") });
        let remove = json!({ "path": HAT, "label": "remove", "ops": [{ "op": "remove", "target": target }] });
        let with = |args: &Value, drop: bool| {
            let mut a = args.clone();
            a["drop"] = drop.into();
            a
        };
        let revert = json!({ "path": HAT });
        let before = h.state().edits();
        for (what, args) in [("effect_edit_revert", &revert), ("effect_edit_apply", &remove)] {
            for args in [args.clone(), with(args, false)] {
                let Reply::Err(no) = edit(&h, what, args) else { panic!("{what} deleted it") };
                assert_eq!(no["said"], "The effect was not changed. Copies you changed would be deleted with it.");
                assert_eq!(no["drops"], json!([{ "path": mid, "changes": 1, "look": false }]));
                assert!(h.state().edits().same_as(&before));
            }
            edit(&h, what, with(args, true)).ok();
            assert!(!edited(&h).contains(&mid), "{what}");
            h.call("undo", json!({})).ok();
            assert!(h.state().edits().same_as(&before));
        }
        // Making the changes again on a newer file that lost the emitter.
        h.call("edits_save", json!({ "replace": true })).ok();
        drop(h);
        f.game(vec![(HAT.into(), starting(7, &[])), (MID.into(), starting(2, &[])), (SPARK.into(), starting(3, &[]))]);
        let h = Harness::new();
        open(&h, &f, &file);
        h.call("edits_load", json!({})).ok();
        let Reply::Err(no) = edit(&h, "effect_edit_replay", revert.clone()) else { panic!("the replay deleted it") };
        assert_eq!((&no["drops"][0]["path"], edited(&h).len()), (&json!(mid), 2));
        edit(&h, "effect_edit_replay", with(&revert, true)).ok();
        assert_eq!(edited(&h).len(), 0);
        // One nothing was changed in, or that was set back by hand, goes without a question.
        let turn = |on: bool| json!([{ "op": "turn", "target": { "on": "child", "index": 0, "name": SPARK.trim_end_matches("_c") }, "enabled": on }]);
        let reset = json!([{ "op": "reset", "at": { "on": "system", "path": ["m_nMaxParticles"] } }]);
        let five = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 5 } }]);
        for steps in [vec![], vec![turn(false), turn(true)], vec![five, reset]] {
            let (_f, h, _) = start();
            let mid = own(&h, &[0]).ok()["path"].as_str().unwrap().to_owned();
            for ops in steps {
                edit(&h, "effect_edit_apply", json!({ "path": mid, "label": "x", "ops": ops })).ok();
            }
            edit(&h, "effect_edit_revert", revert.clone()).ok();
            assert_eq!(edited(&h).len(), 0);
        }
    }

    /// Listing effects while one is edited froze the app: each waited for what the other held.
    #[test]
    fn listing_effects_holds_nothing_while_it_waits_for_the_edits() {
        let (_f, h, _) = start();
        let state = h.state();
        let state: &crate::AppState = &state;
        std::thread::scope(|s| {
            let edits = held(&state.store);
            let list = s.spawn(|| crate::effect::layers(state).is_ok());
            std::thread::sleep(std::time::Duration::from_millis(300));
            let (waits, is_free) = (!list.is_finished(), state.vpk.try_lock().is_ok());
            drop(edits);
            assert!(waits && is_free && list.join().unwrap());
        });
    }

    struct Dice(u64);
    impl Dice {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16) % n.max(1) as u64) as usize
        }
    }

    /// Any commands in any order: nothing starts a file that is nowhere, and a save brings back the same.
    fn at_random(seeds: std::ops::RangeInclusive<u64>) -> (usize, usize) {
        let (mut done, mut most_copies) = (0, 0);
        for seed in seeds {
            let ((f, mut h, file), mut d) = (start(), Dice(seed * 7919));
            let mut trail = Vec::new();
            for _ in 0..25 {
                let copies: Vec<String> = edited(&h).into_iter().filter(|p| p.contains("deadforge")).collect();
                most_copies = most_copies.max(copies.len());
                let all = [[HAT, MID, SPARK, "particles/other.vpcf_c"].map(String::from).to_vec(), copies].concat();
                let p = &all[d.below(all.len())];
                let children = doc(&h, p)["children"].as_array().unwrap().clone();
                let child = children.get(d.below(children.len())).map(|c| json!({ "on": "child", "index": c["index"], "name": c["name"] }));
                let kind = d.below(13);
                let change = |op: Value| edit(&h, "effect_edit_apply", json!({ "path": p, "label": "x", "ops": [op], "drop": true }));
                match (kind, child) {
                    (0 | 1, _) => drop(own(&h, &vec![0; 1 + d.below(2)])),
                    (2 | 3, Some(c)) => drop(edit(&h, "effect_edit_duplicate", json!({ "path": p, "target": c }))),
                    (4, _) => drop(edit(&h, "effect_edit_borrow", json!({ "path": p, "from": all[d.below(all.len())] }))),
                    (5, Some(c)) => drop(change(json!({ "op": "remove", "target": c }))),
                    (6, Some(c)) => drop(change(json!({ "op": "turn", "target": c, "enabled": d.below(2) == 0 }))),
                    (7, _) => drop(most(&h, p, d.below(50) as i64)),
                    (8, _) => drop(edit(&h, "effect_edit_revert", json!({ "path": p, "drop": true }))),
                    (9, _) => drop(h.call(["undo", "undo", "redo"][d.below(3)], json!({}))),
                    (10, _) => {
                        h.call("edits_save", json!({ "replace": true })).ok();
                        let was = held_by(&h);
                        h = Harness::new();
                        open(&h, &f, &file);
                        h.call("edits_load", json!({})).ok();
                        assert!(held_by(&h) == was, "{seed} {trail:?}");
                    }
                    (11, _) => drop(edit(&h, "vfx_hide", json!({ "paths": [p] }))),
                    (12, _) => drop(edit(&h, "vfx_revert", json!({ "paths": [p] }))),
                    _ => continue,
                }
                done += 1;
                trail.push(format!("{kind} {p}"));
                assert_eq!(nowhere(&h), [""; 0], "{seed} {trail:?}");
            }
        }
        (done, most_copies)
    }

    #[test]
    fn whatever_is_hidden_and_copied_nothing_starts_a_missing_file() {
        let (done, copies) = at_random(1..=6);
        assert!(done > 50 && copies > 1, "{done} {copies}");
    }

    #[test]
    #[ignore = "takes minutes"]
    fn whatever_is_hidden_and_copied_for_long() {
        println!("commands and most copies at once: {:?}", at_random(1..=300));
    }

    #[test]
    fn a_copy_nothing_starts_is_not_packed() {
        let (f, h, _) = start();
        most(&h, HAT, 5).ok();
        let left = Own::none(starting(8, &[]).into()).alone();
        held(&h.state().store).vfx_edits.insert("particles/deadforge/x/y/z.vpcf_c".into(), left);
        let out = f.0.join("out_dir.vpk");
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": true })).ok().clone();
        assert_eq!((&r["left_out"], paths(&out)), (&json!(1), vec![HAT.to_owned()]));
    }

    #[test]
    fn a_part_of_another_effect_or_a_new_one_goes_in() {
        let (_f, h, _) = start();
        let all = h.call("effect_edit_new_parts", json!({ "path": HAT, "list": "m_Renderers" })).ok().clone();
        let sprites = all.as_array().unwrap().iter().find(|p| p["class"] == "C_OP_RenderSprites").unwrap().clone();
        let fields = h.call("effect_edit_part_fields", json!({ "path": HAT, "list": "m_Renderers", "part": sprites["part"] })).ok().clone();
        assert!(fields.as_array().unwrap().iter().any(|f| f["field"] == "m_flRadiusScale" && f["state"] != "stored"));
        let add = |list: &str, part: &Value| {
            let ops = json!([{ "op": "insert", "list": list, "index": 0, "part": part }]);
            edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "add", "ops": ops }))
        };
        // The common ones come first, with values.
        assert_eq!((&sprites["is_common"], &sprites["name"]), (&json!(true), &json!("A soft glow")));
        assert!(fields.as_array().unwrap().iter().any(|f| f["field"] == "m_flOverbrightFactor" && f["state"] == "stored"));
        let bare = all.as_array().unwrap().iter().find(|p| p["class"] == "C_OP_RenderSprites" && p["is_common"] == false).unwrap();
        add("m_Renderers", &bare["part"]).ok();
        let target = json!({ "on": "part", "list": "m_Emitters", "index": 0, "class": "C_OP_InstantaneousEmitter" });
        let burst = h.call("effect_edit_part", json!({ "path": SPARK, "target": target })).ok().clone();
        add("m_Emitters", &burst).ok();
        let lists = doc(&h, HAT)["lists"].clone();
        let count = |key: &str| lists.as_array().unwrap().iter().find(|l| l["list"] == key).unwrap()["parts"].as_array().unwrap().len();
        assert_eq!((count("m_Renderers"), count("m_Emitters")), (1, 2));
        assert!(said(add("m_Operators", &burst)).contains("It goes under “How many”."));
    }

    #[test]
    fn changes_go_on_to_the_games_newer_file() {
        let (f, h, file) = start();
        most(&h, HAT, 24).ok();
        let gone = json!([{ "op": "turn", "target": { "on": "child", "index": 0, "name": MID.trim_end_matches("_c") }, "enabled": false }]);
        edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "off", "ops": gone })).ok();
        assert_eq!(
            said(edit(&h, "effect_edit_replay", json!({ "path": HAT }))),
            "Your changes were not made again. They are on the newest version of the file already."
        );
        h.call("edits_save", json!({ "replace": true })).ok();
        drop(h);
        f.game(vec![(HAT.into(), starting(7, &[SPARK])), (SPARK.into(), starting(3, &[]))]);
        let h = Harness::new();
        open(&h, &f, &file);
        h.call("edits_load", json!({})).ok();
        assert_eq!(doc(&h, HAT)["other_start"], true);
        let r = edit(&h, "effect_edit_replay", json!({ "path": HAT })).ok().clone();
        assert_eq!((&r["effect"]["other_start"], r["effect"]["changes"].as_array().unwrap().len()), (&json!(false), 1));
        assert_eq!(r["lost"][0]["change"]["op"], "turn");
        assert!(r["lost"][0]["why"]["said"].as_str().unwrap().starts_with("“mid” was not turned off. The new version of the file"));
        assert_eq!(starts(&h, HAT), [SPARK]);
        h.call("undo", json!({})).ok();
        assert_eq!((&doc(&h, HAT)["other_start"], starts(&h, HAT)), (&json!(true), vec![MID.to_owned()]));
    }
}
