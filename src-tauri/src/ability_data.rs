//! The game's ability data with another effect under a name that the client itself reads.

use std::collections::BTreeMap;
use std::sync::Arc;

use dl_effect_edit::compiled;
use dl_workspace::Blob;
use s2_kv3::{same_values, Document, Path, Value};
use s2_resource::{FourCC, Resource};
use serde::Serialize;
use tauri::State;

use super::effect_copy::left_over;
use super::effect_edit::Now;
use super::{change, view_of, AppState, Edits, Layers, View};

/// The fields of an ability whose effect the client starts by name, all previews: read in its code, the first seen in the game too.
/// Of the others none was shown to be, so they count as the server's, which sends the number of the game's own effect.
pub const CLIENT: [&str; 5] =
    ["m_previewParticle", "m_AOEPreviewParticleOverride", "m_ConePreviewParticleOverride", "m_LinePreviewParticleOverride", "m_TargetingPreviewParticle"];

/// Ability -> field -> the effect's name, without `_c`.
pub type Names = BTreeMap<String, BTreeMap<String, String>>;

/// The ability data with other names in it.
#[derive(Clone)]
pub struct DataEdit {
    pub bytes: Blob,
    pub names: Names,
}

pub fn path() -> &'static str {
    &dl_data::newest().paths.scripts.abilities
}

fn at(ability: &str, field: &str) -> Path {
    Path::root().key(ability).key(field)
}

fn document(file: &[u8]) -> Result<Document, String> {
    s2_resource::kv3::data_document(file, Default::default()).map_err(|e| format!("The ability data cannot be read: {e}"))
}

pub fn read(file: &[u8]) -> Result<Value, String> {
    document(file).map(|d| d.to_value())
}

/// `file` with `names` in it. One where they stand already comes back byte for byte.
pub fn renamed(file: &[u8], names: &Names) -> Result<Vec<u8>, String> {
    let was = document(file)?;
    let mut doc = was.clone();
    for (ability, fields) in names {
        for (field, name) in fields {
            doc.set_str(&at(ability, field), name).map_err(|_| format!("The ability data has no {field} for {ability}."))?;
        }
    }
    if doc == was {
        return Ok(file.to_vec());
    }
    let written = |e: &dyn std::fmt::Display| format!("The ability data cannot be written: {e}");
    let res = Resource::parse(file).map_err(|e| written(&e))?;
    let (block, _) = res.find(FourCC::DATA).ok_or_else(|| written(&"it has no data"))?;
    let mut buf = res.to_buf();
    buf.replace(block, doc.encode().map_err(|e| written(&e))?).map_err(|e| written(&e))?;
    Ok(buf.encode())
}

/// Every effect that a [`CLIENT`] field of `data` names, as a file.
pub fn started(data: &Value) -> impl Iterator<Item = (&str, &str, String)> {
    let all = data.as_object().unwrap_or_default().iter();
    all.flat_map(|(ability, a)| CLIENT.iter().filter_map(move |f| Some((ability.as_str(), *f, a.get(f)?.as_str()?))))
        .filter(|(_, _, name)| !name.is_empty())
        .map(|(a, f, name)| (a, f, compiled(name)))
}

/// The file of the effect that `ability` starts by `field` now.
pub fn current(view: &View, ability: &str, field: &str) -> Result<String, String> {
    let file = view.current(path()).map_err(|e| format!("{}: {e}", path()))?;
    let name = document(&file)?.get(&at(ability, field)).and_then(|n| n.as_str().map(compiled));
    name.ok_or_else(|| format!("The ability data has no {field} for {ability}."))
}

/// Puts `name` into the field `field` of `ability`; without one, that of the game.
pub(super) fn put(e: &mut Edits, layers: &Arc<Layers>, ability: &str, field: &str, name: Option<&str>) -> Result<(), String> {
    if !CLIENT.contains(&field) {
        return Err(format!("Only a preview of an ability can play another effect. As far as Deadforge knows the server starts that of {field}, and a real server knows only the game's own. Change the effect at its own path."));
    }
    let read = |b: Result<Vec<u8>, s2_vpk::VpkError>| b.map_err(|e| format!("{}: {e}", path()));
    let below = read(layers.read(path()))?;
    let game = read(View::new(layers.clone()).game(path()).map(Vec::from))?;
    let (doc, stock) = (document(&below)?, document(&game)?);
    let of = |d: &Document| d.get(&at(ability, field))?.as_str().map(str::to_owned);
    let now = of(&doc).ok_or_else(|| format!("The ability data has no {field} for {ability}."))?;
    let name = name.map(str::to_owned).or_else(|| of(&stock)).unwrap_or_else(|| now.clone());
    let mut names = e.data_edits.get(path()).map(|x| x.names.clone()).unwrap_or_default();
    let fields = names.entry(ability.to_owned()).or_default();
    if name == now {
        fields.remove(field);
    } else {
        fields.insert(field.to_owned(), name);
    }
    names.retain(|_, f| !f.is_empty());
    if names.is_empty() {
        if e.data_edits.contains_key(path()) {
            e.data_edits.remove(path());
        }
        return Ok(());
    }
    let mut bytes = renamed(&below, &names)?;
    // The mod's own file as the game has it again: then the game's very bytes, so no pack holds it.
    if same_values(&document(&bytes)?.root, &stock.root) {
        bytes = game;
    }
    e.data_edits.insert(path().to_owned(), DataEdit { bytes: bytes.into(), names });
    Ok(())
}

/// Puts the names of `e` into the ability data as it is under them now, after an update of the game too. Returns what no longer fits.
pub fn put_again(e: &mut Edits, layers: &Layers) -> Vec<String> {
    let mut lost = Vec::new();
    let Some(old) = e.data_edits.get(path()).cloned() else { return lost };
    let below = match layers.read(path()) {
        Ok(b) => b,
        Err(why) => {
            e.data_edits.remove(path());
            return vec![format!("The ability data cannot be read ({why}). So your abilities play the game's own effects again, not your copies.")];
        }
    };
    let mut names = Names::new();
    for (ability, fields) in old.names {
        let one: Names = [(ability.clone(), fields.clone())].into();
        match renamed(&below, &one) {
            Ok(_) => drop(names.insert(ability, fields)),
            Err(why) => lost.push(format!("{}. So it plays the game's own effect again, not your copy.", why.trim_end_matches('.'))),
        }
    }
    e.data_edits.remove(path());
    if let Some(bytes) = renamed(&below, &names).ok().filter(|_| !names.is_empty()) {
        e.data_edits.insert(path().to_owned(), DataEdit { bytes: bytes.into(), names });
    }
    lost
}

/// An ability whose own effect plays under a name the client reads.
#[derive(Serialize)]
pub struct Preview {
    ability: String,
    field: String,
    /// The game names another one there.
    changed: bool,
}

/// The abilities that name the effect at `effect` where a copy may take its place.
#[tauri::command(async)]
pub fn ability_previews(effect: String, state: State<AppState>) -> Result<Vec<Preview>, String> {
    let (layers, edits) = super::effect::layers(&state)?;
    let view = view_of(layers, &edits);
    let read = |b: Result<Blob, s2_vpk::VpkError>| read(&b.map_err(|e| format!("{}: {e}", path()))?);
    let now = read(view.current(path()))?;
    let mut named = started(&now).filter(|(_, _, p)| *p == effect).peekable();
    if named.peek().is_none() {
        return Ok(Vec::new());
    }
    let game = read(view.game(path()))?;
    let stock: Vec<_> = started(&game).collect();
    Ok(named.map(|x| Preview { ability: x.0.into(), field: x.1.into(), changed: !stock.contains(&x) }).collect())
}

#[derive(Serialize)]
pub struct Set {
    /// The file of the effect that plays now.
    path: String,
    notes: Vec<String>,
}

/// Lets `ability` start `effect` where its data names one in `field`; without `effect`, the game's own again.
#[tauri::command(async)]
pub fn ability_effect_set(ability: String, field: String, effect: Option<String>, state: State<AppState>) -> Result<Set, String> {
    let (of, layers, edits) = state.now()?;
    if let Some(p) = &effect {
        if !p.ends_with(".vpcf_c") || !dl_effect_edit::Files::has(&Now::new(view_of(layers.clone(), &edits), edits), p) {
            return Err(format!("Neither the game nor your mod has the effect {p}."));
        }
    }
    let mut notes = Vec::new();
    let path = change(&state, of, |e| {
        let left = left_over(&layers, e);
        put(e, &layers, &ability, &field, effect.as_deref().map(|p| p.trim_end_matches("_c")))?;
        for p in left_over(&layers, e).difference(&left) {
            let mine = e.vfx_edits.get(p).is_some_and(|x| !x.look.is_none() || x.own.as_ref().is_some_and(|o| o.start != o.bytes));
            if mine {
                notes.push(format!("Nothing starts your copy {p} any more. It stays here with your changes, but no pack holds it."));
            } else {
                e.vfx_edits.remove(p);
            }
        }
        current(&view_of(layers.clone(), e), &ability, &field)
    })?;
    Ok(Set { path, notes })
}

#[cfg(test)]
pub mod tests {
    use s2_kv3::{first_difference, Compression, Flag, Guid, Header, Node, Seg, Version, WireType};
    use s2_resource::ResourceBuf;
    use serde_json::{json, Value as Json};

    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, paths, Files};

    const ICE: &str = "particles/abilities/ice_preview.vpcf";
    const FIELD: &str = "m_previewParticle";

    /// Ability data where each ability has these fields, all naming effects.
    pub fn data(abilities: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
        let name = |s: &str| Node { ty: WireType::String, flag: Some(Flag::ResourceName), value: s2_kv3::Val::String(s.into()) };
        let object = |m: Vec<(String, Node)>| Node::new(WireType::Object, s2_kv3::Val::Object(m));
        let one = |fields: &[(&str, &str)]| object(fields.iter().map(|(f, n)| ((*f).to_owned(), name(n))).collect());
        let root = object(abilities.iter().map(|(a, f)| ((*a).to_owned(), one(f))).collect());
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Zstd, dict_id: 0 };
        let mut buf = ResourceBuf::new(1);
        buf.push(FourCC::RED2, b"red2".to_vec()).unwrap();
        buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
        buf.encode()
    }

    fn names(ability: &str, name: &str) -> Names {
        [(ability.to_owned(), [(FIELD.to_owned(), name.to_owned())].into())].into()
    }

    /// The paths of every value in which two files differ, found by making them equal one by one.
    fn differences(a: &[u8], b: &[u8]) -> Vec<String> {
        let (mut a, b) = (document(a).unwrap(), document(b).unwrap());
        let mut out = Vec::new();
        while let Some(p) = first_difference(&a.root, &b.root) {
            let there = b.get(&p).unwrap().as_str().unwrap().to_owned();
            a.set_str(&p, &there).unwrap();
            out.push(p.segs().iter().map(|s| if let Seg::Key(k) = s { k.clone() } else { "[]".into() }).collect::<Vec<_>>().join("/"));
        }
        out
    }

    /// Every block but the data, and what the data block is without its compression.
    fn alike(a: &[u8], b: &[u8]) -> bool {
        let (a, b) = (Resource::parse(a).unwrap(), Resource::parse(b).unwrap());
        let rest = |r: &Resource<'_>| {
            r.blocks().iter().enumerate().filter(|(_, x)| x.kind != FourCC::DATA).map(|(i, x)| (x.kind, r.block(i).map(<[u8]>::to_vec))).collect::<Vec<_>>()
        };
        rest(&a) == rest(&b)
    }

    #[test]
    fn only_the_name_changes() {
        let file = data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", ICE)]), ("other", &[(FIELD, ICE)])]);
        assert_eq!(renamed(&file, &Names::new()).unwrap(), file);
        assert_eq!(renamed(&file, &names("ice", ICE)).unwrap(), file, "the same name changes no byte");
        let made = renamed(&file, &names("ice", "particles/new.vpcf")).unwrap();
        assert_eq!(differences(&file, &made), ["ice/m_previewParticle"]);
        assert!(alike(&file, &made));
        assert!(renamed(&file, &names("nobody", ICE)).unwrap_err().contains("nobody"));
        assert!(renamed(b"no", &names("ice", ICE)).is_err());
    }

    /// The effect of `ice`, which `other` starts too.
    fn start() -> (Files, Harness) {
        let f = Files::new();
        f.game(vec![
            (format!("{ICE}_c"), effect([1, 0, 0])),
            (path().into(), data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", ICE)]), ("other", &[(FIELD, ICE)])])),
        ]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        (f, h)
    }

    fn own(h: &Harness, ability: &str) -> String {
        edit(h, "ability_effect_own", json!({ "ability": ability, "field": FIELD })).ok()["path"].as_str().unwrap().to_owned()
    }

    fn named(h: &Harness, ability: &str) -> String {
        current(&crate::view(&h.state()).unwrap(), ability, FIELD).unwrap()
    }

    #[test]
    fn an_ability_gets_a_copy_that_is_saved_and_packed_with_the_data() {
        let (f, h) = start();
        let copy = own(&h, "ice");
        assert!(copy.starts_with("particles/deadforge/one_") && copy.ends_with("/by_ability/ice/ice_preview.vpcf_c"), "{copy}");
        assert_eq!((named(&h, "ice"), named(&h, "other")), (copy.clone(), format!("{ICE}_c")));
        assert_eq!(crate::effect_edit::starts(&copy), dl_effect_edit::Starts::ByGame, "the ability's code knows its points");
        let shown = |path: &str| h.call("ability_previews", json!({ "effect": path })).ok().clone();
        assert_eq!(shown(&copy), json!([{ "ability": "ice", "field": FIELD, "changed": true }]));
        assert_eq!(shown(&format!("{ICE}_c")), json!([{ "ability": "other", "field": FIELD, "changed": false }]));
        h.call("edits_save", json!({})).ok();
        let out = f.0.join("out_dir.vpk");
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok().clone();
        assert_eq!((&r["left_out"], &r["unplayed"]), (&Json::Null, &Json::Null));
        let packed = paths(&out);
        assert!(packed.contains(&copy) && packed.contains(&path().to_owned()), "{packed:?}");

        // After an update of the game the names go into its new data, and one whose ability is gone is said.
        own(&h, "other");
        h.call("edits_save", json!({})).ok();
        drop(h);
        let new = data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", "particles/later.vpcf")])]);
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), new.clone())]);
        let h = Harness::new();
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        let notes = h.call("edits_load", json!({})).ok()["notes"].to_string();
        assert!(notes.contains("other") && !notes.contains("ice."), "{notes}");
        let made = crate::view(&h.state()).unwrap().current(path()).unwrap();
        assert_eq!(differences(&new, &made), ["ice/m_previewParticle"]);
        assert_eq!(named(&h, "ice"), copy);
    }

    #[test]
    fn a_save_without_ability_data_under_it_is_said() {
        let (f, h) = start();
        own(&h, "ice");
        h.call("edits_save", json!({})).ok();
        drop(h);
        for (data, said) in [(None, "cannot be read ("), (Some(b"no".to_vec()), ". So it plays the game's own")] {
            let mut files = vec![(format!("{ICE}_c"), effect([1, 0, 0]))];
            files.extend(data.map(|d| (path().to_owned(), d)));
            f.game(files);
            let h = Harness::new();
            open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
            let notes = h.call("edits_load", json!({})).ok()["notes"].to_string();
            assert!(notes.contains(said), "{notes}");
            assert!(h.state().edits().data_edits.is_empty());
        }
    }

    #[test]
    fn the_games_effect_comes_back_and_the_copy_goes() {
        let (_f, h) = start();
        let before = h.state().edits();
        let copy = own(&h, "ice");
        let back = |h: &Harness| edit(h, "ability_effect_set", json!({ "ability": "ice", "field": FIELD })).ok().clone();
        assert_eq!(back(&h), json!({ "path": format!("{ICE}_c"), "notes": [] }));
        let e = h.state().edits();
        assert!(e.data_edits.is_empty() && e.vfx_edits.is_empty());
        h.call("undo", json!({})).ok();
        assert_eq!(named(&h, "ice"), copy);
        h.call("undo", json!({})).ok();
        assert!(h.state().edits().vfx_edits.len() == before.vfx_edits.len() && h.state().edits().data_edits.is_empty());
        // One with work in it stays, and is said.
        let copy = own(&h, "ice");
        let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 7 } }]);
        edit(&h, "effect_edit_apply", json!({ "path": copy, "label": "most", "ops": most })).ok();
        assert!(back(&h)["notes"][0].as_str().unwrap().contains(&copy));
        assert!(h.state().edits().vfx_edits.contains_key(&copy));
    }

    #[test]
    fn only_a_field_the_client_reads_takes_another_effect() {
        let (_f, h) = start();
        let set = |field: &str, effect: &str| edit(&h, "ability_effect_set", json!({ "ability": "ice", "field": field, "effect": effect }));
        let said = |r: Reply| if let Reply::Err(e) = r { e.to_string() } else { panic!("{r:?}") };
        assert!(said(set("m_CastParticle", &format!("{ICE}_c"))).contains("the server starts"));
        assert!(said(set(FIELD, "particles/nowhere.vpcf_c")).contains("Neither the game nor your mod"));
        assert!(said(edit(&h, "ability_effect_own", json!({ "ability": "ice", "field": "m_CastParticle" }))).contains("the server starts"));
        assert!(h.state().edits().data_edits.is_empty() && h.state().edits().vfx_edits.is_empty());
    }

    /// `cargo test -p deadlock-tool the_installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game"]
    fn the_installed_ability_data_goes_out_as_it_came_in() {
        let v = s2_vpk::VpkArchive::open(s2_testkit::Corpus::open().unwrap().install().game_vpk()).unwrap();
        let file = v.read(v.get(path()).unwrap()).unwrap();
        // Untouched: the very bytes.
        assert_eq!(renamed(&file, &names("ability_ice_grenade", "particles/abilities/kelvin/kelvin_ice_grenade_preview.vpcf")).unwrap(), file);
        let new = "particles/deadforge/test_1/by_ability/ability_ice_grenade/kelvin_ice_grenade_preview.vpcf";
        let made = renamed(&file, &names("ability_ice_grenade", new)).unwrap();
        assert_eq!(differences(&file, &made), ["ability_ice_grenade/m_previewParticle"]);
        assert!(alike(&file, &made));
        // There and back: the data written anew holds the same bytes under its compression.
        let back = renamed(&made, &names("ability_ice_grenade", "particles/abilities/kelvin/kelvin_ice_grenade_preview.vpcf")).unwrap();
        assert!(differences(&file, &back).is_empty() && alike(&file, &back));
        // Written anew without a change, the block differs only in how it is compressed.
        let block = Resource::parse(&file).unwrap().data().unwrap().to_vec();
        let anew = document(&file).unwrap().encode().unwrap();
        assert_eq!(s2_kv3::payload(&block).unwrap(), s2_kv3::payload(&anew).unwrap());
        assert_eq!(started(&read(&made).unwrap()).filter(|(_, _, p)| *p == format!("{new}_c")).count(), 1);
    }
}
