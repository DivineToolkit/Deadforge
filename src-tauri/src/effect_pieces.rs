//! Pieces: emitters and effects kept on this computer, to use in any mod. Each is one file with all the effect files of it.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use dl_effect_edit::{compiled, draws, Branch, Files, Refusal};
use dl_model::model_swap::resource_refs;
use serde::{Deserialize, Serialize};
use tauri::State;

use super::effect_copy::{from_a_mod, plain, Copied, Made};
use super::effect_edit::{moment, refuse, Now, OWN};
use super::particle_edit::{Look, Under, VfxEdit};
use super::{backups, extra, AppState};

const FORMAT: u32 = 1;
const NOT_SAVED: &str = "The piece was not saved.";
/// A picture has some twenty thousand letters.
const MOST_PICTURE: usize = 400_000;

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    name: String,
    /// Seconds since 1970.
    at: u64,
    /// As a data address.
    picture: Option<String>,
    /// Made of files a mod brought, not of the game's.
    #[serde(default)]
    of_mod: bool,
    /// Path and file, the emitter that starts the others first.
    files: Vec<(String, String)>,
}

#[derive(Serialize)]
pub struct Piece {
    id: String,
    name: String,
    at: u64,
    picture: Option<String>,
    /// The effects it is made of, the one that starts the others first.
    files: Vec<String>,
    /// Why it cannot be read; the rest is then empty.
    fault: Option<String>,
}

fn dir(state: &AppState) -> PathBuf {
    let opened = state.now().map(|(_, layers, _)| backups::opened_path(state, &layers)).unwrap_or_default();
    extra::data_for(&opened).join("pieces")
}

fn file_of(state: &AppState, id: &str) -> Result<PathBuf, String> {
    let is_name = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !is_name {
        return Err("There is no such piece.".into());
    }
    Ok(dir(state).join(format!("{id}.json")))
}

fn read(file: &Path) -> Result<Saved, String> {
    let bytes = std::fs::read(file).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            "The saved piece cannot be read: it is not there any more. Pick another one, or save it again from its effect.".to_owned()
        }
        _ => format!("The saved piece cannot be read: {e}."),
    })?;
    let newer = "A newer version of Deadforge saved this piece.";
    let saved: Saved = serde_json::from_slice(&bytes).map_err(|_| match serde_json::from_slice::<serde_json::Value>(&bytes) {
        // A whole file of another shape is not a damaged one, and another version may still read it.
        Ok(v) if v.is_object() => match v["format"].as_u64().map(|f| f.cmp(&u64::from(FORMAT))) {
            Some(Ordering::Greater) => newer.into(),
            Some(Ordering::Less) => "An older version of Deadforge saved this piece, and this one cannot read it. Save the piece again from its effect.".into(),
            _ => "This version of Deadforge cannot read this piece. Its file is whole, so the version that saved it may still read it.".into(),
        },
        _ => "The file of the piece is damaged, so it cannot be used. Delete it and save the piece again.".to_owned(),
    })?;
    if saved.format > FORMAT {
        return Err(newer.into());
    }
    if saved.files.is_empty() {
        return Err("The file of the piece is damaged: it holds no effect.".into());
    }
    Ok(saved)
}

/// The effect files of a piece, under names no mod has.
pub(super) fn files(state: &AppState, id: &str) -> Result<Vec<Copied>, String> {
    let saved = read(&file_of(state, id)?)?;
    let one = |(path, text): (String, String)| {
        let bytes = STANDARD.decode(text).map_err(|e| format!("The file of the piece is damaged: {e}."))?;
        Ok(Copied { path, bytes: bytes.into() })
    };
    saved.files.into_iter().map(one).collect()
}

/// Whether a piece was made of files a mod brought.
pub(super) fn is_of_a_mod(state: &AppState, id: &str) -> bool {
    file_of(state, id).and_then(|f| read(&f)).is_ok_and(|s| s.of_mod)
}

/// Effects as they are seen in the game, but never hidden.
struct Seen<'a>(&'a Now);

impl Files for Seen<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let bytes = self.0.read(path)?;
        let look = self.0.edits().vfx_edits.get(path).map(|e| Look { hidden: false, ..e.look.clone() });
        let Some(look) = look.filter(|l| !l.is_none()) else { return Some(bytes) };
        let made = VfxEdit::make(&Under { bytes: bytes.clone().into(), is_made: false }, None, look).ok()?;
        Some(made.map_or(bytes, |m| m.bytes.into()))
    }
    fn has(&self, path: &str) -> bool {
        self.0.has(path)
    }
}

/// Keeps the effect at `path`, with all it starts, as the piece `name`. The path in the answer is the piece's.
#[tauri::command(async)]
pub fn piece_save(path: String, name: String, picture: Option<String>, state: State<AppState>) -> Result<Made, Refusal> {
    let not = |why: String| refuse(NOT_SAVED, &why, None);
    let name = name.trim();
    if name.is_empty() {
        return Err(not("It has no name.".into()));
    }
    let now = moment(&state, &path)?;
    let seen = Seen(&now.files);
    let branch = Branch::read(&path, &seen, NOT_SAVED)?;
    if branch.is_empty() {
        return Err(not("Nothing is in it yet. Add an emitter or a part first.".into()));
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for p in branch.paths() {
        let base = format!("{OWN}piece/{}", plain(p));
        let all = std::iter::once(format!("{base}.vpcf_c")).chain((2..).map(|n| format!("{base}_{n}.vpcf_c")));
        let free = all.into_iter().find(|n| names.values().all(|t| t != n)).unwrap_or_default();
        names.insert(p.to_owned(), free);
    }
    let made = branch.copies(&names, &[], "", &seen, NOT_SAVED)?;
    let saved = Saved {
        format: FORMAT,
        name: name.chars().take(80).collect(),
        at: std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        picture: picture.filter(|p| p.starts_with("data:image/") && p.len() < MOST_PICTURE),
        of_mod: from_a_mod(now.files.view(), branch.paths()),
        files: made.into_iter().map(|(p, b)| (p, STANDARD.encode(b))).collect(),
    };
    let dir = dir(&state);
    let wrong = |e: std::io::Error| not(format!("{e}."));
    std::fs::create_dir_all(&dir).map_err(wrong)?;
    let ids = std::iter::once(plain(name)).chain((2..).map(|n| format!("{}_{n}", plain(name))));
    let id = ids.into_iter().find(|id| !dir.join(format!("{id}.json")).exists()).unwrap_or_default();
    let bytes = serde_json::to_vec(&saved).map_err(|e| not(format!("{e}.")))?;
    let part = dir.join(format!("{id}.part"));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, dir.join(format!("{id}.json")))).map_err(wrong)?;

    Ok(Made { path: id, notes: notes(&path, &branch, &seen) })
}

/// What a saved piece does not hold, and what may surprise its user.
fn notes(path: &str, branch: &Branch, seen: &Seen) -> Vec<String> {
    let now = seen.0;
    let view = now.view();
    let layers = view.layers();
    let game = |p: &str| layers.opened_game() || layers.base().is_some_and(|b| b.get(p).is_some()) || now.is_the_engines(p);
    let brought = |p: &str| view.is_edited(p) || (!layers.opened_game() && layers.top().get(p).is_some());
    let changed_file = |p: &str| brought(p) && view.current(p).ok() != view.game(p).ok();
    let (theirs, own): (Vec<String>, Vec<String>) = branch.uses().into_iter().partition(|u| game(&compiled(u)));
    let (changed, kept): (Vec<String>, Vec<String>) = theirs.into_iter().partition(|u| changed_file(&compiled(u)));
    let below = changed_below(kept.iter().map(|u| compiled(u)).collect(), |p| view.current(p).ok(), changed_file);
    let names = |all: &[String]| all.iter().map(|u| u.rsplit('/').next().unwrap_or(u)).collect::<Vec<_>>().join(", ");
    let mut notes = Vec::new();
    if !draws(path, seen, |_| false) {
        notes.push("Nothing in it draws, so it shows nothing by itself.".to_owned());
    }
    if !own.is_empty() {
        notes.push(format!("It uses {}, which the game does not have. Another mod needs that file too.", names(&own)));
    }
    if !changed.is_empty() {
        notes.push(format!("Your mod changes {}, which it uses. The piece does not hold that change: other mods show the game's own.", names(&changed)));
    }
    let below: Vec<String> = below.iter().map(|p| p.trim_end_matches("_c").to_owned()).filter(|p| !changed.contains(p)).collect();
    if !below.is_empty() {
        let what = "which its materials or models use. The piece does not hold that change: other mods show the game's own.";
        notes.push(format!("Your mod changes {}, {what}", names(&below)));
    }
    notes
}

/// More files than anything an effect draws with names.
const MOST_BELOW: usize = 2000;

/// The changed files that these name, and those that these name, each once.
fn changed_below<B: AsRef<[u8]>>(mut all: Vec<String>, read: impl Fn(&str) -> Option<B>, is_changed: impl Fn(&str) -> bool) -> Vec<String> {
    let mut changed = Vec::new();
    let mut at = 0;
    while let Some(path) = all.get(at).filter(|_| at < MOST_BELOW).cloned() {
        at += 1;
        // Textures name nothing, and are large.
        if path.ends_with(".vtex_c") {
            continue;
        }
        for p in read(&path).and_then(|b| resource_refs(b.as_ref()).ok()).unwrap_or_default() {
            if all.contains(&p) || changed.contains(&p) {
                continue;
            }
            if is_changed(&p) { &mut changed } else { &mut all }.push(p);
        }
    }
    changed
}

/// Every piece, the newest first. One that cannot be read says why.
#[tauri::command(async)]
pub fn piece_list(state: State<AppState>) -> Vec<Piece> {
    let files = std::fs::read_dir(dir(&state)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json"));
    let one = |p: PathBuf| {
        let id = p.file_stem()?.to_str()?.to_owned();
        Some(match read(&p) {
            Ok(s) => Piece { id, name: s.name, at: s.at, picture: s.picture, files: s.files.into_iter().map(|(p, _)| p).collect(), fault: None },
            Err(why) => {
                let at = p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                Piece { name: id.replace('_', " "), id, at: at.map_or(0, |d| d.as_secs()), picture: None, files: Vec::new(), fault: Some(why) }
            }
        })
    };
    let mut all: Vec<Piece> = files.filter_map(one).collect();
    all.sort_by(|a, b| (b.at, &a.name).cmp(&(a.at, &b.name)));
    all
}

/// Deletes a piece. Copies of it in mods stay.
#[tauri::command(async)]
pub fn piece_delete(id: String, state: State<AppState>) -> Result<(), String> {
    std::fs::remove_file(file_of(&state, &id)?).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "The piece was not deleted: it is not there any more. Open the list again to see the pieces you have.".to_owned(),
        _ => format!("The piece was not deleted: {e}."),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, error, open, Files};

    const HAT: &str = "particles/hat.vpcf_c";
    const KID: &str = "particles/a/kid.vpcf_c";
    const TWIN: &str = "particles/b/kid.vpcf_c";

    #[test]
    fn a_piece_that_is_gone_is_said_in_words() {
        let (_f, h) = start();
        let said = "The piece was not deleted: it is not there any more. Open the list again to see the pieces you have.";
        assert_eq!(error(h.call("piece_delete", json!({ "id": "gone" }))), said);
        let said = "The saved piece cannot be read: it is not there any more. Pick another one, or save it again from its effect.";
        assert_eq!(super::read(std::path::Path::new("no/such.json")).err().as_deref(), Some(said));
    }

    fn start() -> (Files, Harness) {
        let f = Files::new();
        let mut hat = s2_particle::ParticleFile::read(&effect([1, 0, 0])).unwrap();
        hat.upgrade().unwrap();
        for c in [KID, TWIN] {
            hat.add_child(9, c.trim_end_matches("_c")).unwrap();
        }
        let game = [(HAT, hat.write().unwrap()), (KID, effect([2, 0, 0])), (TWIN, effect([3, 0, 0]))];
        f.game(game.into_iter().map(|(p, b)| (p.to_owned(), b)).collect());
        let (h, own) = (Harness::new(), f.a_mod("one_dir.vpk"));
        open(&h, &f, &own);
        (f, h)
    }

    fn all(h: &Harness) -> Vec<Value> {
        h.call("piece_list", json!({})).ok().as_array().unwrap().clone()
    }

    #[test]
    fn a_piece_saved_in_one_mod_opens_in_another() {
        let (f, h) = start();
        let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 24 } }]);
        edit(&h, "effect_edit_apply", json!({ "path": KID, "label": "most", "ops": most })).ok();
        edit(&h, "vfx_hide", json!({ "paths": [KID] })).ok();
        let saved = h.call("piece_save", json!({ "path": HAT, "name": " My hat ", "picture": "data:image/png;base64,AA" })).ok().clone();
        assert_eq!(saved["path"], "my_hat");
        assert_eq!(h.call("piece_save", json!({ "path": HAT, "name": "My hat", "picture": "http://x" })).ok()["path"], "my_hat_2");

        // Another mod, whose own files are as the game has them.
        let other = f.a_mod("two_dir.vpk");
        let h = Harness::new();
        open(&h, &f, &other);
        let list = all(&h);
        let p = list.iter().find(|p| p["id"] == "my_hat").unwrap();
        assert_eq!((list.len(), &p["name"], &p["picture"]), (2, &json!("My hat"), &json!("data:image/png;base64,AA")));
        assert_eq!(
            p["files"],
            json!(["particles/deadforge/piece/hat.vpcf_c", "particles/deadforge/piece/kid.vpcf_c", "particles/deadforge/piece/kid_2.vpcf_c"])
        );
        let from = json!({ "path": TWIN, "from": p["files"][0], "piece": "my_hat" });
        assert_eq!(h.call("effect_edit_borrow_plan", from.clone()).ok()["files"].as_array().unwrap().len(), 3);
        let made = edit(&h, "effect_edit_borrow", from).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(h.state().edits().vfx_edits.len(), 4);
        let doc = h.call("effect_edit_open", json!({ "path": made })).ok().clone();
        let kid = format!("{}_c", doc["children"][0]["name"].as_str().unwrap());
        assert!(!kid.contains("/piece/"), "{kid}");
        let bytes = h.state().edits().vfx_edits[&kid].bytes.clone();
        let kid = s2_particle::ParticleFile::read(&bytes).unwrap();
        assert_eq!(kid.system().get("m_nMaxParticles").and_then(|n| n.as_i64()), Some(24), "with what was changed, and not hidden");

        h.call("piece_delete", json!({ "id": "my_hat" })).ok();
        assert_eq!(all(&h).len(), 1);
        for id in ["my_hat", "../x", ""] {
            assert!(matches!(h.call("piece_delete", json!({ "id": id })), Reply::Err(_)), "{id}");
        }
    }

    #[test]
    fn a_piece_is_not_empty_and_tells_what_it_lacks() {
        const SHAPE: &str = "particles/a/shape.vsnap_c";
        let (f, h) = start();
        let hat = crate::creator_tests::effect([1, 0, 0]);
        f.game(vec![(HAT.to_owned(), hat), (SHAPE.to_owned(), vec![1])]);
        let own = f.0.join("mods").join("shape_dir.vpk");
        s2_vpk::write_vpk(&own, &[(SHAPE.to_owned(), vec![2])]).unwrap();
        open(&h, &f, &own);
        let empty = edit(&h, "effect_new", json!({ "name": "empty" })).ok()["path"].clone();
        let Reply::Err(e) = h.call("piece_save", json!({ "path": empty, "name": "x", "picture": null })) else { panic!() };
        assert_eq!(e["said"], "The piece was not saved. Nothing is in it yet. Add an emitter or a part first.");
        assert!(all(&h).is_empty());

        let notes = |h: &Harness| h.call("piece_save", json!({ "path": HAT, "name": "x", "picture": null })).ok()["notes"].clone();
        let blind = "Nothing in it draws, so it shows nothing by itself.";
        assert_eq!(notes(&h), json!([blind]));
        let shape =
            json!([{ "op": "set", "at": { "on": "system", "path": ["m_hSnapshot"] }, "value": { "kind": "file", "name": SHAPE.trim_end_matches("_c") } }]);
        edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "shape", "ops": shape })).ok();
        let changed = "Your mod changes shape.vsnap, which it uses. The piece does not hold that change: other mods show the game's own.";
        assert_eq!(notes(&h), json!([blind, changed]));
        // The same bytes as the game's are no change.
        s2_vpk::write_vpk(&own, &[(SHAPE.to_owned(), vec![1])]).unwrap();
        let h = Harness::new();
        open(&h, &f, &own);
        edit(&h, "effect_edit_apply", json!({ "path": HAT, "label": "shape", "ops": shape })).ok();
        assert_eq!(notes(&h), json!([blind]));
    }

    #[test]
    fn a_changed_texture_of_a_material_is_told() {
        const MODEL: &str = "m/a.vmdl_c";
        const MATERIAL: &str = "m/a.vmat_c";
        const SKIN: &str = "m/skin.vtex_c";
        const OTHER: &str = "m/other.vtex_c";
        let names = |all: &[&str]| {
            let refs: Vec<_> = all.iter().map(|n| s2_resource::rerl::ExtRef::named(n.trim_end_matches("_c"))).collect();
            let mut buf = s2_resource::ResourceBuf::new(1);
            buf.push(s2_resource::FourCC::RERL, s2_resource::rerl::write(&refs)).unwrap();
            buf.encode()
        };
        // The material names its model back.
        let read = |p: &str| match p {
            MODEL => Some(names(&[MATERIAL])),
            MATERIAL => Some(names(&[SKIN, OTHER, MODEL])),
            _ => None,
        };
        assert_eq!(super::changed_below(vec![MODEL.into()], read, |p| p == SKIN), [SKIN]);
        assert!(super::changed_below(vec![MODEL.into()], read, |_| false).is_empty());
    }

    #[test]
    fn a_damaged_or_newer_piece_says_so_and_can_be_deleted() {
        let (f, h) = start();
        let pieces = f.0.join("mods").join("test-saves").join("pieces");
        std::fs::create_dir_all(&pieces).unwrap();
        std::fs::write(pieces.join("bad.json"), b"{").unwrap();
        std::fs::write(pieces.join("new.json"), br#"{"format":9,"name":"n","at":1,"picture":null,"files":[]}"#).unwrap();
        std::fs::write(pieces.join("old.json"), br#"{"format":0,"name":"n"}"#).unwrap();
        std::fs::write(pieces.join("other.json"), br#"{"format":1,"name":"n","at":1,"picture":null,"files":[{"path":"a"}]}"#).unwrap();
        std::fs::write(pieces.join("plain.json"), br#"{"name":"n"}"#).unwrap();
        std::fs::write(pieces.join("my_empty.json"), br#"{"format":1,"name":"n","at":1,"picture":null,"files":[]}"#).unwrap();
        let mut list = all(&h);
        list.sort_by_key(|p| p["id"].to_string());
        let fault = |i: usize| list[i]["fault"].as_str().unwrap();
        assert_eq!((list.len(), &list[1]["name"]), (6, &json!("my empty")));
        assert!(fault(0).contains("damaged") && fault(1).contains("no effect") && fault(2).contains("newer version"));
        assert!(fault(3).contains("older version"), "{}", fault(3));
        // Only a lower number is older, and a whole file is never to be thrown away.
        assert!([4, 5].iter().all(|i| fault(*i).starts_with("This version of Deadforge cannot read")), "{} {}", fault(4), fault(5));
        assert!((2..6).all(|i| !fault(i).to_lowercase().contains("delete")));
        h.call("piece_delete", json!({ "id": "bad" })).ok();
        assert_eq!(all(&h).len(), 5);
        let Reply::Err(e) = edit(&h, "effect_edit_borrow", json!({ "path": HAT, "from": "x", "piece": "new" })) else { panic!() };
        assert_eq!(e["said"], "The emitter was not added. A newer version of Deadforge saved this piece.");
    }
}
