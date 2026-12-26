//! Effects of a mod under names the game does not have: which of them it never plays.
//!
//! The server names an effect by the number of its path, and the client only looks that up: a new name does nothing.
//! The client starts by name only what a [`CLIENT`] field of the ability data names, and what another file starts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dl_effect_edit::{compiled, Files as _};
use s2_kv3::Value;
use s2_resource::{rerl, FourCC, Resource};
use s2_vpk::{VpkArchive, VpkEntry};
use serde::Serialize;
use tauri::State;

use super::ability_data::{self, CLIENT};
use super::effect_copy::{of_the_mod, without_left_over};
use super::effect_edit::Now;
use super::packing::game_path;
use super::{open_archive, view_of, AppState, Edits, Layers};

/// Effects that a pack would hold and the game would never play.
#[derive(Debug, Default, Serialize)]
pub struct Unplayed {
    /// Those nothing starts, with what only they start. A pack may go without them.
    pub paths: BTreeSet<String>,
    /// What to tell the creator.
    pub said: String,
}

/// What a pack leaves out of the mod.
#[derive(Default)]
pub struct Omit {
    pub media: bool,
    pub effects: BTreeSet<String>,
}

impl From<bool> for Omit {
    fn from(media: bool) -> Omit {
        Omit { media, effects: BTreeSet::new() }
    }
}

const SERVER: &str = "As far as is known the server starts these effects. It tells your game the number of the game's own file, which your game only looks up, so a new name never plays on a real server. Put each file at the path of the game's effect it replaces:";
const NOBODY: &str = "The game has no effects of these names, and nothing in your mod starts them. Put each file at the path of the game's effect it replaces. Only the preview of an ability can have a new name, and then your mod must hold the ability data with that name in it:";

fn scripts(v: &VpkArchive) -> impl Iterator<Item = VpkEntry<'_>> {
    v.entries().into_iter().filter(|e| is_script(e.path()))
}

fn is_script(path: &str) -> bool {
    path.starts_with("scripts/") && path.ends_with(".vdata_c")
}

fn read(file: &[u8]) -> Option<Value> {
    s2_resource::kv3::data_document(file, Default::default()).ok().map(|d| d.to_value())
}

/// Every effect named in `v`, with the way to it.
fn named(v: &Value, way: &mut Vec<String>, out: &mut dyn FnMut(&[String], String)) {
    if let Some(s) = v.as_str().filter(|s| s.contains(".vpcf")) {
        out(way, compiled(s.rsplit(':').next().unwrap_or(s).trim_matches('"')));
    }
    for (k, v) in v.as_object().unwrap_or_default() {
        way.push(k.clone());
        named(v, way, out);
        way.pop();
    }
    v.as_array().unwrap_or_default().iter().for_each(|v| named(v, way, out));
}

/// The effects that a file which is none starts: a model, a clip.
fn started_by(file: &[u8]) -> Vec<String> {
    let res = Resource::parse(file).ok();
    let list = res.as_ref().and_then(|r| r.find(FourCC::RERL)).and_then(|(_, b)| rerl::read(b).ok()).unwrap_or_default();
    list.into_iter().filter(|r| r.name.ends_with(".vpcf")).map(|r| compiled(&r.name)).collect()
}

/// Takes what `from` starts, down to the last, out of `new`.
fn play(new: &mut BTreeSet<String>, all: &BTreeMap<String, BTreeSet<String>>, from: impl IntoIterator<Item = String>) {
    let mut next: Vec<String> = from.into_iter().collect();
    while let Some(p) = next.pop() {
        if new.remove(&p) {
            next.extend(all.get(&p).into_iter().flatten().cloned());
        }
    }
}

/// What the game would never play of a pack of the mod with `edits`; nothing when the game's files are not known.
pub fn unplayed(layers: &Arc<Layers>, edits: &Edits, only_edits: bool) -> Result<Unplayed, String> {
    let direct = layers.opened_game();
    let Some(game) = layers.base().or_else(|| direct.then(|| layers.top())) else { return Ok(Unplayed::default()) };
    let view = view_of(layers.clone(), edits);
    let made: BTreeMap<String, _> = without_left_over(layers, edits).0.into_iter().map(|(p, b)| (game_path(&p), b)).collect();
    // The mod's files that no edit replaces.
    let own: Vec<VpkEntry<'_>> =
        if direct { Vec::new() } else { layers.top().entries().into_iter().filter(|e| !made.contains_key(&game_path(e.path()))).collect() };
    let paths = made.keys().cloned().chain(own.iter().map(|e| game_path(e.path())));
    let files = Now::new(view.clone(), edits.clone());
    let stock = |p: &String| game.get(p).is_some() || files.is_the_engines(p);
    let all_new: BTreeSet<String> = paths.filter(|p| p.ends_with(".vpcf_c") && !stock(p)).collect();

    let gone = |n: &&String| !files.has(&compiled(n));
    for (ability, fields) in edits.data_edits.values().flat_map(|d| &d.names) {
        if let Some(name) = fields.values().find(gone) {
            return Err(format!(
                "{ability} is to play your copy {name}, which is not in the mod any more. Give the ability the game's own effect back first (Effects page)."
            ));
        }
    }
    if all_new.is_empty() {
        return Ok(Unplayed::default());
    }

    let all: BTreeMap<String, BTreeSet<String>> = of_the_mod(&view, edits).into_iter().map(|(p, s)| (game_path(&p), s)).collect();
    let mut new = all_new.clone();
    play(&mut new, &all, all.iter().filter(|(p, _)| !all_new.contains(*p)).flat_map(|(_, s)| s).cloned());

    // The scripts of the mod: what the client reads in them, and what only the server does.
    let mut server: BTreeMap<String, String> = BTreeMap::new();
    let mut client = Vec::new();
    let mut script = |path: &str, file: &[u8]| {
        let Some(v) = read(file) else { return };
        let data = path == ability_data::path();
        named(&v, &mut Vec::new(), &mut |way, effect| match way {
            [_, field] if data && CLIENT.contains(&field.as_str()) => client.push(effect),
            _ if all_new.contains(&effect) => drop(server.entry(effect).or_insert_with(|| way.join(", "))),
            _ => {}
        });
    };
    made.iter().filter(|(p, _)| is_script(p)).for_each(|(p, b)| script(p, b));
    for e in own.iter().filter(|e| is_script(&game_path(e.path()))) {
        script(&game_path(e.path()), &layers.top().read(*e).map_err(|x| x.to_string())?);
    }
    play(&mut new, &all, client);

    // The slow part, only for what is left: other files of the mod, and names the game's own scripts give.
    let idle = |p: &str| [".vpcf_c", ".vtex_c", ".vsnd_c", ".vdata_c"].iter().any(|x| p.ends_with(x)) || !p.ends_with("_c");
    if !new.is_empty() {
        play(&mut new, &all, made.iter().filter(|(p, _)| !idle(p)).flat_map(|(_, b)| started_by(b)));
        for e in own.iter().filter(|e| !idle(e.path())) {
            play(&mut new, &all, started_by(&layers.top().read(*e).map_err(|x| x.to_string())?));
        }
    }
    if !new.is_empty() || !server.is_empty() {
        let mut stock = Vec::new();
        for v in scripts(game).filter_map(|e| read(&game.read(e).ok()?)) {
            named(&v, &mut Vec::new(), &mut |_, effect| stock.push(effect));
        }
        server.retain(|p, _| !stock.contains(p));
        play(&mut new, &all, stock);
    }

    let packed = |p: &String| !only_edits || made.contains_key(p);
    new.retain(packed);
    server.retain(|p, _| packed(p));
    let below: BTreeSet<&String> = new.iter().flat_map(|p| all.get(p).into_iter().flatten().filter(move |c| *c != p)).collect();
    let nobody: Vec<&String> = new.iter().filter(|p| !server.contains_key(*p)).collect();
    let first: Vec<&String> = nobody.iter().filter(|p| !below.contains(**p)).copied().collect();
    let nobody = if first.is_empty() && server.is_empty() { nobody } else { first };
    let mut said = Vec::new();
    if !server.is_empty() {
        said.push(format!("{SERVER} {}.", listed(server.iter().map(|(p, by)| format!("{p} ({by})")).collect())));
    }
    if !nobody.is_empty() {
        said.push(format!("{NOBODY} {}.", listed(nobody.into_iter().cloned().collect())));
    }
    Ok(Unplayed { paths: new, said: said.join("\n\n") })
}

fn listed(all: Vec<String>) -> String {
    let more = all.len().saturating_sub(5);
    let shown = all.into_iter().take(5).collect::<Vec<_>>().join(", ");
    if more > 0 {
        format!("{shown} and {more} more")
    } else {
        shown
    }
}

/// What a pack goes without. Refuses one with effects the game never plays, unless they are to be left out.
pub fn omitted(layers: &Arc<Layers>, edits: &Edits, only_edits: bool, media: bool, leave_out: bool) -> Result<Omit, String> {
    let found = unplayed(layers, edits, only_edits)?;
    if !found.said.is_empty() && !leave_out {
        return Err(format!("Nothing was packed. {}", found.said));
    }
    Ok(Omit { media, effects: found.paths })
}

/// Asked before a pack: the effects it could go without, if any.
#[tauri::command(async)]
pub fn pack_unplayed(only_edits: bool, state: State<AppState>) -> Result<Option<Unplayed>, String> {
    let layers = open_archive(&state)?;
    Ok(Some(unplayed(&layers, &state.edits(), only_edits)?).filter(|u| !u.said.is_empty()))
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value as Json};

    use crate::ability_data::{self, tests::data};
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{effect, error, open, paths, Files};
    use crate::held;

    const ICE: &str = "particles/ice.vpcf";
    const BOOM: &str = "particles/boom.vpcf";
    const NEW: &str = "particles/new.vpcf";
    const CHILD: &str = "particles/child.vpcf";
    const FIELD: &str = "m_previewParticle";

    fn file(name: &str) -> String {
        format!("{name}_c")
    }

    fn starting(children: &[&str]) -> Vec<u8> {
        let mut f = s2_particle::ParticleFile::read(&effect([1, 0, 0])).unwrap();
        f.upgrade().unwrap();
        for c in children {
            f.add_child(9, c).unwrap();
        }
        f.write().unwrap()
    }

    fn abilities(preview: &str, boom: &str) -> (String, Vec<u8>) {
        (ability_data::path().into(), data(&[("ice", &[(FIELD, preview), ("m_ExplodeParticle", boom)])]))
    }

    /// The mod with `files` over a game where the client starts one effect and the server another.
    fn with(files: Vec<(String, Vec<u8>)>) -> (Files, Harness) {
        let f = Files::new();
        f.game(vec![(file(ICE), effect([1, 0, 0])), (file(BOOM), effect([2, 0, 0])), abilities(ICE, BOOM)]);
        let own = f.a_mod("one_dir.vpk");
        s2_vpk::write_vpk(&own, &files).unwrap();
        let h = Harness::new();
        open(&h, &f, &own);
        (f, h)
    }

    /// The files packed, or why none were.
    fn pack(f: &Files, h: &Harness, leave: bool) -> Result<Vec<String>, String> {
        let out = f.0.join("out_dir.vpk");
        let asked = h.call("pack_unplayed", json!({ "onlyEdits": false })).ok().clone();
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": false, "leaveUnplayed": leave }));
        if matches!(r, crate::command_golden::harness::Reply::Err(_)) {
            let said = error(r);
            assert!(said.ends_with(asked["said"].as_str().unwrap()));
            return Err(said);
        }
        assert!(leave || asked == Json::Null);
        Ok(paths(&out))
    }

    #[test]
    fn an_effect_at_the_path_of_the_game_is_packed() {
        let (f, h) = with(vec![(file(BOOM), effect([9, 0, 0])), (file(ICE), effect([9, 0, 0]))]);
        assert_eq!(pack(&f, &h, false).unwrap(), [file(BOOM), file(ICE)]);
    }

    #[test]
    fn a_new_name_plays_as_the_child_of_an_effect_that_plays() {
        let (f, h) = with(vec![(file(BOOM), starting(&[NEW])), (file(NEW), starting(&[CHILD])), (file(CHILD), effect([9, 0, 0]))]);
        assert_eq!(pack(&f, &h, false).unwrap().len(), 3);
    }

    #[test]
    fn a_new_name_for_the_client_needs_the_changed_ability_data() {
        let files = vec![(file(NEW), starting(&[CHILD])), (file(CHILD), effect([9, 0, 0]))];
        let (f, h) = with([files.clone(), vec![abilities(NEW, BOOM)]].concat());
        assert_eq!(pack(&f, &h, false).unwrap().len(), 3);
        // Without the data nothing starts it, nor what it starts itself.
        let (f, h) = with([files, vec![("a.txt".into(), b"a".to_vec())]].concat());
        let said = pack(&f, &h, false).unwrap_err();
        assert!(said.contains("your mod must hold the ability data") && said.contains(&file(NEW)) && !said.contains(CHILD), "{said}");
        assert!(!f.0.join("out_dir.vpk").exists());
        assert_eq!(pack(&f, &h, true).unwrap(), ["a.txt"]);
    }

    #[test]
    fn a_new_name_for_the_server_is_refused_with_the_reason() {
        let (f, h) = with(vec![(file(NEW), starting(&[CHILD])), (file(CHILD), effect([9, 0, 0])), abilities(ICE, NEW)]);
        let said = pack(&f, &h, false).unwrap_err();
        assert!(!said.contains(CHILD), "{said}");
        assert!(said.contains("never plays on a real server") && said.contains("(ice, m_ExplodeParticle)"), "{said}");
        assert_eq!(pack(&f, &h, true).unwrap(), [ability_data::path()]);
        // The client plays it too: it is still said, and stays in the pack.
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), abilities(NEW, NEW)]);
        assert!(pack(&f, &h, false).unwrap_err().contains("real server"));
        assert_eq!(pack(&f, &h, true).unwrap().len(), 2);
    }

    #[test]
    fn a_name_the_game_gives_or_a_clip_starts_is_no_new_one() {
        // The game's data names it, and the game has lost the file.
        let (f, h) = with(vec![(file(BOOM), effect([9, 0, 0]))]);
        f.game(vec![(file(ICE), effect([1, 0, 0])), abilities(ICE, BOOM)]);
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        assert_eq!(pack(&f, &h, false).unwrap(), [file(BOOM)]);
        let mut clip = s2_resource::ResourceBuf::new(1);
        clip.push(s2_resource::FourCC::RERL, s2_resource::rerl::write(&[s2_resource::rerl::ExtRef::named(NEW)])).unwrap();
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), ("models/a.vnmclip_c".into(), clip.encode())]);
        assert_eq!(pack(&f, &h, false).unwrap().len(), 2);
    }

    #[test]
    fn an_ability_whose_copy_is_gone_is_said() {
        let (f, h) = with(vec![("a.txt".into(), b"a".to_vec())]);
        h.call("ability_effect_own", json!({ "ability": "ice", "field": FIELD })).ok();
        assert_eq!(h.call("pack_unplayed", json!({ "onlyEdits": true })).ok(), &Json::Null);
        held(&h.state().store).vfx_edits.clear();
        let out = f.0.join("out_dir.vpk");
        let said = error(h.call("pack_vpk", json!({ "output": out, "onlyEdits": false, "leaveUnplayed": true })));
        assert!(said.contains("not in the mod any more"), "{said}");
    }
}
