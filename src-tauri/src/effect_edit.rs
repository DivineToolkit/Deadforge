//! Editing one effect file. The result is a particle edit of the mod; the recolor page's work lies on top of it.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use dl_effect_edit::{
    plain_textures, same_effect, shape, At, Doc, FieldView, Files, Lost, NeedView, NewPart, On, Op, PartData, Places, PlainTexture, ProblemView, Refusal,
    Session, Shape, SnapshotView, Starts,
};
use s2_particle::List;
use s2_vpk::VpkArchive;
use serde::Serialize;
use tauri::State;

use super::particle_edit::{without_look, Look, Own, Under, VfxEdit, MEANWHILE};
use super::{change, effect_copy, held, view_of, AppState, Blob, Edits, View};

/// Where the app puts effect files of its own: only effects and the ability data of the mod name those.
pub(super) const OWN: &str = "particles/deadforge/";

const NOT_CHANGED: &str = "The effect was not changed.";

/// The effects of the open mod that were edited since it was opened, by path.
#[derive(Default)]
pub struct Editing(pub(super) Mutex<HashMap<String, Open>>);

pub(super) struct Open {
    /// The number of its mod.
    of: u64,
    session: Session,
}

/// The files as they are now, over the engine's own. A hidden effect still counts with what it starts.
pub(super) struct Now {
    view: View,
    edits: Edits,
    core: OnceCell<Option<VpkArchive>>,
}

impl Now {
    pub fn new(view: View, edits: Edits) -> Now {
        Now { view, edits, core: OnceCell::new() }
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn edits(&self) -> &Edits {
        &self.edits
    }

    fn core(&self) -> Option<&VpkArchive> {
        let open = || {
            let layers = self.view.layers();
            let game = layers.base().or_else(|| layers.opened_game().then(|| layers.top()))?;
            VpkArchive::open(game.dir_path().parent()?.parent()?.join("core").join("pak01_dir.vpk")).ok()
        };
        self.core.get_or_init(open).as_ref()
    }

    /// Whether the engine itself comes with `path`.
    pub fn is_the_engines(&self, path: &str) -> bool {
        self.core().is_some_and(|c| c.get(path).is_some())
    }
}

impl Files for Now {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if let Some(e) = self.edits.vfx_edits.get(path) {
            return without_look(&self.view, path, Some(e)).ok().map(Vec::from);
        }
        if self.view.contains(path) {
            return self.view.current(path).ok().map(Vec::from);
        }
        let core = self.core()?;
        core.read(core.get(path)?).ok()
    }

    fn has(&self, path: &str) -> bool {
        self.view.contains(path) || self.is_the_engines(path)
    }
}

/// What a command works on, of one moment.
pub(super) struct Moment {
    pub of: u64,
    pub files: Now,
    pub under: Under,
    /// The particle edit there is.
    pub edit: Option<VfxEdit>,
}

impl Moment {
    /// The file editing starts from. One from a save that does not say how it was made is taken as it is.
    pub fn start(&self) -> &Blob {
        match &self.edit {
            Some(VfxEdit { own: Some(o), .. }) => &o.start,
            Some(e) if e.look.is_none() => &e.bytes,
            _ => &self.under.bytes,
        }
    }

    /// The file the editor works on now, without the recolor.
    fn at(&self) -> &Blob {
        self.edit.as_ref().and_then(|e| e.own.as_ref()).map_or_else(|| self.start(), |o| &o.bytes)
    }

    /// What the editor changed, also when that is nothing yet.
    pub fn own(&self) -> Own {
        self.edit.as_ref().and_then(|e| e.own.clone()).unwrap_or_else(|| Own::none(self.start().clone()))
    }

    pub fn look(&self) -> Look {
        self.edit.as_ref().map(|e| e.look.clone()).unwrap_or_default()
    }
}

/// Why a command changed nothing.
#[derive(Debug, Serialize)]
pub struct No {
    #[serde(flatten)]
    why: Refusal,
    /// What a creator made that would go too. Called again with `drop`, the command does it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drops: Vec<Dropped>,
}

#[derive(Debug, Serialize)]
pub struct Dropped {
    path: String,
    /// How much the editor changed in it.
    changes: usize,
    /// Recolored or hidden.
    look: bool,
    /// The effect the command is about, not a copy that goes with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    here: bool,
}

impl Dropped {
    /// What is lost with `gone`; `left` are the edits that stay.
    fn of(path: &str, gone: &VfxEdit, left: &Edits, here: bool) -> Option<Dropped> {
        // An older version of the app kept no list.
        let unlisted = usize::from(gone.own.is_none() && gone.look.is_none());
        let changes = gone.own.as_ref().map_or(unlisted, |o| if same_effect(&o.start, &o.bytes) { 0 } else { o.changes.by_hand() });
        // A copy brings the look of what it was made from; while that has it nothing is lost.
        let look = !gone.look.is_none() && !left.vfx_edits.values().any(|x| x.look == gone.look);
        (changes > 0 || look).then(|| Dropped { path: path.to_owned(), changes, look, here })
    }
}

impl From<Refusal> for No {
    fn from(why: Refusal) -> No {
        No { why, drops: Vec::new() }
    }
}

pub(super) fn refuse(lead: &str, why: &str, detail: Option<String>) -> Refusal {
    Refusal { said: format!("{lead} {why}"), detail, reopen: false }
}

pub(super) fn moment(state: &AppState, path: &str) -> Result<Moment, Refusal> {
    let not = |why: &str, detail: Option<String>| refuse("This effect cannot be edited.", why, detail);
    let (of, layers, edits) = state.now().map_err(|e| not("Open a mod first.", Some(e)))?;
    if !path.ends_with(".vpcf_c") {
        return Err(not("It is no effect file.", Some(path.to_owned())));
    }
    let edit = edits.vfx_edits.get(path).cloned();
    let view = view_of(layers, &edits);
    let under = Under::of(&view, path, edit.as_ref()).map_err(|e| not("Neither the game nor your mod has it.", Some(e)))?;
    Ok(Moment { of, under, edit, files: Now::new(view, edits) })
}

/// Who may start the effect at `path`.
pub(super) fn starts(path: &str) -> Starts {
    if path.starts_with(OWN) && !effect_copy::is_of_ability(path) {
        Starts::AsChild
    } else {
        Starts::ByGame
    }
}

/// The session of `path` at the file there is now: another when an undo or a loaded save led to one it does not know.
fn session<'a>(open: &'a mut HashMap<String, Open>, path: &str, now: &Moment) -> Result<&'a mut Open, Refusal> {
    open.retain(|_, o| o.of == now.of);
    let known = match open.get_mut(path).filter(|o| o.session.start() == now.start()) {
        Some(o) => o.session.follow(now.at())?,
        None => false,
    };
    if !known {
        let o = now.own();
        let session = Session::resume(path, o.start, o.bytes, starts(path), &o.changes)?;
        open.insert(path.to_owned(), Open { of: now.of, session });
    }
    open.get_mut(path).ok_or_else(|| refuse(NOT_CHANGED, "Open it again.", None))
}

#[derive(Serialize)]
pub struct Edited {
    #[serde(flatten)]
    doc: Doc,
    /// The file editing starts from is not the one the mod or the game has now.
    other_start: bool,
    /// Changed by an older version of the app, which kept no list of it.
    unlisted: bool,
    /// The recolor page changed its colours; that lies on top.
    recolored: bool,
    /// It draws nothing in the game.
    hidden: bool,
    problems: Vec<ProblemView>,
    needs: Vec<NeedView>,
    snapshots: Vec<SnapshotView>,
}

impl Edited {
    fn of(o: &Open, now: &Moment) -> Edited {
        let (problems, needs) = o.session.judge(&now.files);
        let look = now.look();
        let recolored = look.recolor.is_some() || look.heat.is_some();
        let unlisted = now.edit.as_ref().is_some_and(|e| e.own.is_none() && e.look.is_none());
        let other_start = *o.session.start() != now.under.bytes;
        Edited { doc: o.session.doc(), other_start, unlisted, recolored, hidden: look.hidden, problems, needs, snapshots: o.session.snapshots() }
    }
}

/// The effect file as the editor shows it, with what was changed.
#[tauri::command(async)]
pub fn effect_edit_open(path: String, state: State<AppState>) -> Result<Edited, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session_view(&mut open, &path, &now)
}

/// Every setting of a part, a child, the emitter itself or an object within them.
#[tauri::command(async)]
pub fn effect_edit_fields(path: String, at: At, state: State<AppState>) -> Result<Vec<FieldView>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now)?.session.fields(&at)
}

#[derive(Serialize)]
pub struct Applied {
    effect: Edited,
    /// False when everything already was as asked.
    changed: bool,
    /// What the creator should know about the change.
    notes: Vec<String>,
}

/// Makes one step of changes, all or none. `drop`: also when copies with changes go with it.
#[tauri::command(async)]
pub fn effect_edit_apply(path: String, label: String, ops: Vec<Op>, drop: Option<bool>, state: State<AppState>) -> Result<Applied, No> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let o = session(&mut open, &path, &now)?;
    let plan = o.session.plan(&label, ops, &now.files)?;
    let (changed, notes) = (plan.is_change(), plan.notes().to_vec());
    if changed {
        let own = Own { start: now.start().clone(), bytes: plan.bytes().clone(), changes: Arc::new(plan.saved()) };
        let own = Some(own).filter(|o| !(plan.is_back() && o.start == now.under.bytes));
        keep(&state, &path, &now, own, drop)?;
    }
    o.session.commit(plan);
    Ok(Applied { effect: Edited::of(o, &now), changed, notes })
}

/// Writes the effect with the editor's changes `own` under the look it has.
fn keep(state: &AppState, path: &str, now: &Moment, own: Option<Own>, drop: Option<bool>) -> Result<(), No> {
    put_all(state, now, NOT_CHANGED, vec![Put::of(path, now, own)?], drop)
}

/// An effect's file to write, and the edit that was there when it was made.
pub(super) struct Put {
    path: String,
    was: Option<Blob>,
    made: Option<VfxEdit>,
    /// What was changed in it before is lost.
    instead: bool,
}

impl Put {
    /// The effect with the editor's changes `own` under the look it has.
    pub fn of(path: &str, now: &Moment, own: Option<Own>) -> Result<Put, Refusal> {
        let made = VfxEdit::make(&now.under, own, now.look());
        let made = made.map_err(|e| refuse(NOT_CHANGED, "Its recolor cannot be put on the change. Undo the recolor first.", Some(e)))?;
        Ok(Put { instead: false, ..Put::instead(path, now, made) })
    }

    /// The effect as `made`, whatever was changed in it before.
    pub fn instead(path: &str, now: &Moment, made: Option<VfxEdit>) -> Put {
        Put { path: path.to_owned(), was: now.edit.as_ref().map(|e| e.bytes.clone()), made, instead: true }
    }

    /// A file that is nowhere yet.
    pub fn new(path: String, made: VfxEdit) -> Put {
        Put { path, was: None, made: Some(made), instead: false }
    }
}

/// Writes all of them or none. Copies that nothing starts any more go too. What a creator changed goes only when `drop` says so.
pub(super) fn put_all(state: &AppState, now: &Moment, lead: &str, all: Vec<Put>, drop: Option<bool>) -> Result<(), No> {
    let mut drops = Vec::new();
    let layers = now.files.view.layers().clone();
    let put = change(state, now.of, |e| {
        if all.iter().any(|p| e.vfx_edits.get(&p.path).map(|x| &x.bytes) != p.was.as_ref()) {
            return Err(MEANWHILE.into());
        }
        let left = effect_copy::left_over(&layers, e);
        let mut lost = Vec::new();
        for p in all {
            let old = match p.made {
                Some(m) => e.vfx_edits.insert(p.path.clone(), m),
                None => e.vfx_edits.remove(&p.path),
            };
            lost.extend(old.filter(|_| p.instead).map(|o| (p.path, o)));
        }
        let gone: Vec<_> = effect_copy::left_over(&layers, e).difference(&left).filter_map(|p| Some((p.clone(), e.vfx_edits.remove(p)?))).collect();
        drops.extend(lost.iter().filter_map(|(p, old)| Dropped::of(p, old, e, true)));
        drops.extend(gone.iter().filter_map(|(p, old)| Dropped::of(p, old, e, false)));
        // A question names every copy that goes, also one nothing was changed in.
        if !drops.is_empty() {
            for (p, _) in &gone {
                if !drops.iter().any(|d| d.path == *p) {
                    drops.push(Dropped { path: p.clone(), changes: 0, look: false, here: false });
                }
            }
        }
        if drops.is_empty() || drop == Some(true) {
            Ok(())
        } else {
            let here = drops.iter().any(|d| d.here);
            Err(if here { "What you changed there would be lost." } else { "Copies you changed would be deleted with it." }.into())
        }
    });
    put.map_err(|why| No { why: refuse(lead, &why, None), drops })
}

#[derive(Serialize)]
pub struct Replayed {
    effect: Edited,
    /// The changes that do not fit the new file, each with why.
    lost: Vec<Lost>,
}

/// Makes the editor's changes again on the version of the file the mod or the game has now.
#[tauri::command(async)]
pub fn effect_edit_replay(path: String, drop: Option<bool>, state: State<AppState>) -> Result<Replayed, No> {
    const LEAD: &str = "Your changes were not made again.";
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let new = &now.under.bytes;
    let own = now.edit.as_ref().and_then(|e| e.own.as_ref()).filter(|o| o.start != *new);
    let own = own.ok_or_else(|| refuse(LEAD, "They are on the newest version of the file already.", None))?;
    let (session, lost) = Session::replay(&path, &own.start, new.clone(), starts(&path), (*own.changes).clone(), &now.files)?;
    let own = Own { start: new.clone(), bytes: session.bytes().clone(), changes: Arc::new(session.saved()) };
    put_all(&state, &now, LEAD, vec![Put::of(&path, &now, session.is_changed().then_some(own))?], drop)?;
    open.insert(path.clone(), Open { of: now.of, session });
    let now = moment(&state, &path)?;
    Ok(Replayed { effect: session_view(&mut open, &path, &now)?, lost })
}

fn session_view(open: &mut HashMap<String, Open>, path: &str, now: &Moment) -> Result<Edited, Refusal> {
    session(open, path, now).map(|o| Edited::of(o, now))
}

fn list_of(key: &str) -> Result<List, Refusal> {
    List::from_key(key).ok_or_else(|| refuse("The parts cannot be shown.", "There is no such list.", Some(key.to_owned())))
}

/// Every kind of part the game takes in a list of this effect, ready to put in: first the common ones, with values.
#[tauri::command(async)]
pub fn effect_edit_new_parts(path: String, list: String, state: State<AppState>) -> Result<Vec<NewPart>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let (s, list) = (&session(&mut open, &path, &now)?.session, list_of(&list)?);
    Ok(s.common(list).into_iter().chain(s.addable(list)).collect())
}

/// The changes that give an effect without parts a first emitter.
#[tauri::command(async)]
pub fn effect_edit_first_ops(path: String, state: State<AppState>) -> Result<Vec<Op>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now)?.session.first_parts()
}

/// The settings a part would have in a list of this effect.
#[tauri::command(async)]
pub fn effect_edit_part_fields(path: String, list: String, part: PartData, state: State<AppState>) -> Result<Vec<FieldView>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now)?.session.part_fields(list_of(&list)?, &part)
}

/// A part of the effect `path`, to put into another one.
#[tauri::command(async)]
pub fn effect_edit_part(path: String, target: On, state: State<AppState>) -> Result<PartData, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    session(&mut open, &path, &now)?.session.part(&target)
}

/// The changes that make new particles start at fixed places, or without `places` that take those away.
#[tauri::command(async)]
pub fn effect_edit_place_ops(path: String, places: Option<Places>, state: State<AppState>) -> Result<Vec<Op>, Refusal> {
    let mut open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    let s = &session(&mut open, &path, &now)?.session;
    places.map_or_else(|| s.unplace(), |p| s.place(&p))
}

/// The plain textures the game or the mod has.
#[tauri::command(async)]
pub fn effect_edit_plain_textures(state: State<AppState>) -> Result<Vec<PlainTexture>, Refusal> {
    let (_, layers, edits) = state.now().map_err(|e| refuse("The textures cannot be shown.", "Open a mod first.", Some(e)))?;
    let view = view_of(layers, &edits);
    Ok(plain_textures(&Now::new(view, edits)))
}

/// The snapshots the game or the mod has, by name.
#[tauri::command(async)]
pub fn effect_edit_shapes(state: State<AppState>) -> Result<Vec<Shape>, Refusal> {
    let (_, layers, edits) = state.now().map_err(|e| refuse("The snapshots cannot be shown.", "Open a mod first.", Some(e)))?;
    let view = view_of(layers, &edits);
    let named = view.layers().entries().filter(|(_, e)| e.extension() == "vsnap_c").map(|(_, e)| e.path().to_owned());
    let all: BTreeSet<String> = named.collect();
    Ok(all.iter().filter_map(|p| shape(p, &view.current(p).ok()?)).collect())
}

/// Takes back everything the editor changed in an effect. Its recolor stays.
#[tauri::command(async)]
pub fn effect_edit_revert(path: String, drop: Option<bool>, state: State<AppState>) -> Result<(), No> {
    let _open = held(&state.effect_edit.0);
    let now = moment(&state, &path)?;
    // One without a list goes back to the file below too.
    if now.edit.as_ref().is_some_and(|e| e.own.is_some() || e.look.is_none()) {
        keep(&state, &path, &now, None, drop)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{json, Value};

    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, Files};
    use crate::{held, VfxEdit};

    const PATH: &str = "particles/hat.vpcf_c";

    fn start() -> (Files, Harness, std::path::PathBuf) {
        let f = Files::new();
        f.game(vec![(PATH.into(), effect([200, 40, 0])), ("particles/other.vpcf_c".into(), effect([1, 2, 3]))]);
        let (h, own) = (Harness::new(), f.a_mod("one_dir.vpk"));
        open(&h, &f, &own);
        (f, h, own)
    }

    fn most(value: i64) -> Value {
        json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": value } }])
    }

    fn apply(h: &Harness, ops: Value) -> Reply {
        edit(h, "effect_edit_apply", json!({ "path": PATH, "label": "most", "ops": ops }))
    }

    fn opened(h: &Harness) -> Value {
        h.call("effect_edit_open", json!({ "path": PATH })).ok().clone()
    }

    /// What the file holds as it would be packed.
    fn in_file(h: &Harness) -> Option<i64> {
        let v = crate::view(&h.state()).unwrap().current(PATH).unwrap();
        s2_particle::ParticleFile::read(&v).unwrap().system().get("m_nMaxParticles").and_then(|n| n.as_i64())
    }

    fn count(h: &Harness) -> usize {
        opened(h)["changes"].as_array().unwrap().len()
    }

    #[test]
    fn a_step_is_a_particle_edit_and_the_apps_undo_takes_it_back() {
        let (_f, h, _) = start();
        assert_eq!((in_file(&h), count(&h)), (None, 0));
        let r = apply(&h, most(24)).ok().clone();
        assert_eq!((&r["changed"], &r["notes"], &r["effect"]["other_start"]), (&json!(true), &json!([]), &json!(false)));
        apply(&h, most(25)).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(25), 1));
        assert_eq!(h.call("edit_state", json!({})).ok()["edits"], 1);
        h.call("undo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1));
        h.call("undo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h), h.state().edits().vfx_edits.len()), (None, 0, 0));
        h.call("redo", json!({})).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1));
        edit(&h, "vfx_revert", json!({ "paths": [PATH] })).ok();
        assert_eq!((in_file(&h), count(&h)), (Some(24), 1), "that is for recolors");
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!((in_file(&h), count(&h), h.state().edits().vfx_edits.len()), (None, 0, 0));
        // Going back by hand leaves nothing either.
        apply(&h, most(24)).ok();
        apply(&h, json!([{ "op": "reset", "at": { "on": "system", "path": ["m_nMaxParticles"] } }])).ok();
        assert_eq!((count(&h), h.state().edits().vfx_edits.len()), (0, 0));
    }

    #[test]
    fn a_refused_step_leaves_the_mod_as_it_was() {
        let (_f, h, _) = start();
        apply(&h, most(24)).ok();
        let before = h.state().edits();
        let both = json!([most(9)[0], { "op": "add_child", "index": 0, "name": "particles/gone.vpcf" }]);
        let Reply::Err(e) = apply(&h, both) else { panic!("it was taken") };
        assert_eq!(e["said"], "Nothing was changed. The effect would need “particles/gone.vpcf”, and neither the game nor your mod has it.");
        assert_eq!(e["reopen"], false);
        assert!(h.state().edits().same_as(&before));
        let Reply::Err(e) = apply(&h, json!([{ "op": "renumber", "points": [[0, 5]] }])) else { panic!("it was taken") };
        assert!(e["said"].as_str().unwrap().starts_with("The control points kept their numbers."), "{e}");
        assert!(h.state().edits().same_as(&before));
        apply(&h, json!([{ "op": "add_child", "index": 0, "name": "particles/other.vpcf" }])).ok();
        assert_eq!(opened(&h)["children"][0]["name"], "particles/other.vpcf");
    }

    /// A snapshot of points on a line, one unit apart.
    fn line(count: i64) -> Vec<u8> {
        use s2_kv3::{Compression, Document, Header, Node, Value as V, Version};
        let places: Vec<u8> = (0..count).flat_map(|i| [0.0, i as f32, 0.0]).flat_map(f32::to_le_bytes).collect();
        let text = |k: &str, v: &str| (k.to_owned(), V::String(v.into()));
        let int = |k: &str, v| (k.to_owned(), V::Int(v));
        let place = V::Object(vec![text("name", "position"), text("type", "float3"), int("data_offset", 0), int("data_size", 12 * count)]);
        let root = V::Object(vec![int("num_particles", count), ("attributes".into(), V::Array(vec![place]))]);
        let header = Header { version: Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
        let mut buf = s2_resource::ResourceBuf::new(1);
        buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&root, Version::V5).unwrap()).encode().unwrap()).unwrap();
        // The top bit says that the bytes are stored as they are.
        buf.push(s2_resource::FourCC::SNAP, [&(places.len() as u32 | 0x8000_0000).to_le_bytes()[..], &places].concat()).unwrap();
        buf.encode()
    }

    #[test]
    fn snapshots_are_offered_by_how_their_points_lie() {
        let f = Files::new();
        f.game(vec![("particles/line.vsnap_c".into(), line(3)), ("particles/torn.vsnap_c".into(), vec![1]), (PATH.into(), effect([1, 0, 0]))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let all = h.call("effect_edit_shapes", json!({})).ok().clone();
        let dots = json!([[1.0, 0.5], [0.5, 0.5], [0.0, 0.5]]);
        assert_eq!(all, json!([{ "file": "particles/line.vsnap", "points": 3, "holds": ["position"], "size": [0.0, 2.0, 0.0], "dots": dots }]));
    }

    #[test]
    fn a_first_emitter_goes_only_into_an_empty_effect() {
        let (_f, h, _) = start();
        let Reply::Err(e) = h.call("effect_edit_first_ops", json!({ "path": PATH })) else { panic!("it has parts") };
        assert_eq!(e["said"], "The parts were not added. There are parts in it already.");
        let made = edit(&h, "effect_new", json!({ "name": "first" })).ok()["path"].clone();
        let ops = h.call("effect_edit_first_ops", json!({ "path": made })).ok().clone();
        // The page passes them on as they are.
        assert!(ops.as_array().unwrap().iter().all(|o| o["op"] == "insert" && o["index"].as_u64().unwrap() < 9));
        let named = |o: &Value| o["list"].as_str().unwrap().to_owned();
        assert_eq!(ops.as_array().unwrap().iter().map(named).collect::<BTreeSet<_>>().len(), 4);
    }

    #[test]
    fn a_saved_and_loaded_edit_goes_on_from_its_file() {
        let (f, h, own) = start();
        apply(&h, most(24)).ok();
        let radius = json!({ "op": "set", "at": { "on": "system", "path": ["m_flConstantRadius"] }, "value": { "kind": "float", "value": 0.1 } });
        apply(&h, json!([radius, { "op": "add_child", "index": 0, "name": "particles/other.vpcf" }])).ok();
        let list = opened(&h)["changes"].clone();
        assert_eq!(list.as_array().unwrap().len(), 3);
        h.call("edits_save", json!({ "replace": true })).ok();
        let saved = h.state().edits().vfx_edits[PATH].bytes.clone();
        // The same next step without a restart.
        apply(&h, most(30)).ok();
        let unbroken = opened(&h)["changes"].clone();
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        assert_eq!(h.state().edits().vfx_edits[PATH].bytes, saved);
        let doc = opened(&h);
        assert_eq!((&doc["other_start"], in_file(&h), &doc["changes"]), (&json!(false), Some(24), &list));
        let fields = h.call("effect_edit_fields", json!({ "path": PATH, "at": { "on": "system", "path": [] } })).ok().clone();
        let most_now = fields.as_array().unwrap().iter().find(|f| f["field"] == "m_nMaxParticles").unwrap();
        assert_eq!((&most_now["state"], &most_now["value"]), (&json!("stored"), &json!({ "kind": "int", "value": 24 })));
        apply(&h, most(30)).ok();
        assert_eq!((in_file(&h), &opened(&h)["changes"]), (Some(30), &unbroken));
        // Packed as every other edit is.
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok();
        let v = s2_vpk::VpkArchive::open(&out).unwrap();
        assert_eq!(v.read(v.get(PATH).unwrap()).unwrap(), h.state().edits().vfx_edits[PATH].bytes);
    }

    #[test]
    fn fixed_places_are_steps_like_any_other_and_are_saved() {
        let (f, h, own) = start();
        let places = |at: Value| json!({ "at": at, "point": 0, "again": false });
        let to = |h: &Harness, places: Value| {
            let ops = h.call("effect_edit_place_ops", json!({ "path": PATH, "places": places })).ok().clone();
            apply(h, ops).ok();
        };
        let fixed = |h: &Harness| opened(h)["places"]["fixed"].clone();
        let two = places(json!([[0.0, 0.0, 8.0], [16.0, -4.0, 8.0]]));
        let three = places(json!([[0.0, 0.0, 8.0], [16.0, -4.0, 8.0], [32.0, 0.0, 0.5]]));
        assert_eq!(fixed(&h), Value::Null);
        to(&h, two.clone());
        assert_eq!(fixed(&h), two);
        to(&h, three.clone());
        assert_eq!(fixed(&h), three);
        h.call("undo", json!({})).ok();
        assert_eq!(fixed(&h), two);
        h.call("redo", json!({})).ok();
        let changes = opened(&h)["changes"].clone();
        h.call("edits_save", json!({ "replace": true })).ok();
        let saved = h.state().edits().vfx_edits[PATH].bytes.clone();
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        assert_eq!((fixed(&h), &opened(&h)["changes"]), (three, &changes));
        assert_eq!(h.state().edits().vfx_edits[PATH].bytes, saved);
        to(&h, Value::Null);
        assert_eq!(fixed(&h), Value::Null);
        let none = h.call("effect_edit_place_ops", json!({ "path": PATH, "places": places(json!([])) }));
        let Reply::Err(e) = none else { panic!("it was taken") };
        assert!(e.to_string().contains("The places were not changed."), "{e}");
    }

    /// What a creator sees of the three: the number the editor set, the blue of the recolor, and whether it draws.
    fn seen(h: &Harness) -> (Option<i64>, Option<f64>, bool) {
        let v = crate::view(&h.state()).unwrap().current(PATH).unwrap();
        let v: Value = serde_json::from_str(&dl_vfx::raw_json(&v, usize::MAX).unwrap()).unwrap();
        (in_file(h), v["m_ConstantColor"][2].as_f64(), v["m_Emitters"].as_array().is_some_and(|e| !e.is_empty()))
    }

    fn do_one(h: &Harness, what: &str) {
        let recolor = json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false });
        match what {
            "edit" => apply(h, most(24)).ok(),
            "recolor" => edit(h, "vfx_apply", json!({ "paths": [PATH], "recolor": recolor })).ok(),
            "hide" => edit(h, "vfx_hide", json!({ "paths": [PATH] })).ok(),
            _ => panic!("{what}"),
        };
    }

    /// The mod saved after `what`, opened on a game without the effect.
    fn without_its_file(what: &[&str]) -> (Files, Harness) {
        let (f, h, own) = start();
        what.iter().for_each(|w| do_one(&h, w));
        h.call("edits_save", json!({ "replace": true })).ok();
        drop(h);
        f.game(vec![("particles/other.vpcf_c".into(), effect([1, 2, 3]))]);
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        (f, h)
    }

    #[test]
    fn a_recolor_whose_file_is_gone_is_not_made_on_itself() {
        let half = json!({ "mode": "shift", "t": { "hue": 0.0, "sat": 1.0, "val": 0.5 } });
        for look in ["recolor", "hide"] {
            let (_f, h) = without_its_file(&[look]);
            let before = h.state().edits();
            for (what, args) in [("vfx_apply", json!({ "paths": [PATH], "recolor": half })), ("vfx_hide", json!({ "paths": [PATH] }))] {
                let said = edit(&h, what, args).ok()[0]["error"].as_str().unwrap().to_owned();
                assert!(said.starts_with("Neither the game nor your mod has this effect any more"), "{said}");
            }
            let Reply::Err(no) = apply(&h, most(24)) else { panic!("it was edited") };
            assert_eq!(no["said"], "This effect cannot be edited. Neither the game nor your mod has it.");
            assert!(h.state().edits().same_as(&before));
            let list = h.call("vfx_list", json!({ "includeGame": false, "heroes": null })).ok().clone();
            assert_eq!((&list["files"][0]["path"], &list["files"][0]["error"]), (&json!(PATH), &Value::Null));
            edit(&h, "vfx_revert", json!({ "paths": [PATH] })).ok();
            assert_eq!(h.state().edits().vfx_edits.len(), 0);
        }
    }

    #[test]
    fn an_edit_whose_file_is_gone_goes_on_from_its_start_and_can_be_dropped() {
        let (_f, h) = without_its_file(&["edit", "recolor"]);
        let was = seen(&h);
        do_one(&h, "recolor");
        assert_eq!((seen(&h), count(&h)), (was, 1));
        edit(&h, "vfx_revert", json!({ "paths": [PATH] })).ok();
        assert_eq!(seen(&h), (Some(24), Some(0.0), true));
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!(h.state().edits().vfx_edits.len(), 0);
    }

    #[test]
    fn heat_and_hiding_keep_the_recolor_and_a_new_one_takes_the_heat() {
        let (_f, h, _) = start();
        let look = |h: &Harness| h.state().edits().vfx_edits[PATH].look.clone();
        do_one(&h, "recolor");
        let recolor = look(&h).recolor;
        edit(&h, "vfx_heat", json!({ "paths": [PATH], "stops": [{ "pos": 0.0, "rgb": [255, 255, 255] }, { "pos": 1.0, "rgb": [128, 0, 0] }] })).ok();
        do_one(&h, "hide");
        assert!(look(&h).recolor == recolor && recolor.is_some() && look(&h).heat.is_some() && look(&h).hidden);
        do_one(&h, "recolor");
        assert!(look(&h).recolor == recolor && look(&h).heat.is_none());
    }

    #[test]
    fn the_editor_the_recolor_and_hiding_never_wipe_each_other() {
        let all = ["edit", "recolor", "hide"];
        let mut files = Vec::new();
        for a in 0..3 {
            for b in (0..3).filter(|b| *b != a) {
                let order = [all[a], all[b], all[3 - a - b]];
                let (f, h, own) = start();
                let mut done: Vec<&str> = Vec::new();
                for what in order {
                    do_one(&h, what);
                    done.push(what);
                    let has = |x: &str| done.contains(&x);
                    let want = (has("edit").then_some(24), Some(if has("recolor") { 200.0 } else { 0.0 }), !has("hide"));
                    assert_eq!(seen(&h), want, "{done:?}");
                }
                files.push(h.state().edits().vfx_edits[PATH].bytes.clone());
                let doc = opened(&h);
                assert_eq!((&doc["recolored"], &doc["hidden"], count(&h)), (&json!(true), &json!(true), 1), "{order:?}");
                // Again after a save and a restart, and each taken away alone.
                h.call("edits_save", json!({ "replace": true })).ok();
                let h = Harness::new();
                open(&h, &f, &own);
                h.call("edits_load", json!({})).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(24), Some(200.0), false), 1), "{order:?}");
                edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
                assert_eq!((seen(&h), count(&h)), ((None, Some(200.0), false), 0), "{order:?}");
                apply(&h, most(25)).ok();
                edit(&h, "vfx_revert", json!({ "paths": null })).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(25), Some(0.0), true), 1), "{order:?}");
                h.call("undo", json!({})).ok();
                assert_eq!((seen(&h), count(&h)), ((Some(25), Some(200.0), false), 1), "{order:?}");
            }
        }
        assert!(files.iter().all(|x| *x == files[0]), "the order leaves no trace");
    }

    #[test]
    fn a_save_that_does_not_say_how_an_effect_was_made_goes_on_from_its_file() {
        let (_f, h, _) = start();
        let bytes = effect([9, 9, 9]).into();
        held(&h.state().store).vfx_edits.insert(PATH.into(), VfxEdit { bytes, changed: 1, skipped: 0, look: Default::default(), own: None });
        assert_eq!((&opened(&h)["other_start"], &opened(&h)["unlisted"], count(&h)), (&json!(true), &json!(true), 0));
        apply(&h, most(24)).ok();
        assert_eq!(opened(&h)["unlisted"], false);
        assert_eq!(seen(&h), (Some(24), Some(9.0), true));
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!((seen(&h).1, h.state().edits().vfx_edits.len()), (Some(0.0), 0));
    }

    #[test]
    fn an_effect_set_back_by_hand_can_leave_the_old_file() {
        let (f, h, own) = start();
        apply(&h, most(24)).ok();
        h.call("edits_save", json!({ "replace": true })).ok();
        drop(h);
        f.game(vec![(PATH.into(), effect([7, 40, 0]))]);
        let h = Harness::new();
        open(&h, &f, &own);
        h.call("edits_load", json!({})).ok();
        apply(&h, json!([{ "op": "reset", "at": { "on": "system", "path": ["m_nMaxParticles"] } }])).ok();
        assert_eq!((count(&h), &opened(&h)["other_start"], h.state().edits().vfx_edits.len()), (0, &json!(true), 1), "still the old file");
        edit(&h, "effect_edit_revert", json!({ "path": PATH })).ok();
        assert_eq!((&opened(&h)["other_start"], h.state().edits().vfx_edits.len()), (&json!(false), 0));
    }

    #[test]
    fn a_step_for_a_mod_that_was_left_is_dropped() {
        let (f, h, _) = start();
        let other = f.a_mod("two_dir.vpk");
        let game = f.game_vpk();
        *held(&h.state().meanwhile) = Some(Box::new(move |s| {
            let layers = crate::Layers::new(crate::VpkArchive::open(&other).unwrap(), Some(crate::VpkArchive::open(&game).unwrap()));
            *held(&s.vpk) = Some(std::sync::Arc::new(layers));
            *held(&s.store) = Default::default();
            s.mod_no.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        let Reply::Err(e) = apply(&h, most(24)) else { panic!("it was taken") };
        assert!(e["said"].as_str().unwrap().contains("dropped"), "{e}");
        assert_eq!((in_file(&h), count(&h)), (None, 0));
    }

    #[test]
    fn a_change_made_meanwhile_is_kept() {
        let (_f, h, _) = start();
        *held(&h.state().meanwhile) = Some(Box::new(|s| {
            let bytes = effect([9, 9, 9]).into();
            held(&s.store).vfx_edits.insert(PATH.into(), VfxEdit { bytes, changed: 1, skipped: 0, look: Default::default(), own: None });
        }));
        let Reply::Err(e) = apply(&h, most(24)) else { panic!("it was taken") };
        assert_eq!(e["said"], "The effect was not changed. Something else changed it at the same moment. Try again.");
        assert_eq!((in_file(&h), opened(&h)["other_start"].clone()), (None, json!(true)));
    }
}
