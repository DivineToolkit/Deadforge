//! Effects of a mod under names the game does not have: which of them it never plays.
//!
//! The server names an effect by the number of its path, and the client only looks that up: a new name does nothing.
//! The client starts by name only what [`ability_data::started`] finds in the ability data, and what another file starts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dl_effect_edit::{compiled, Files as _};
use s2_kv3::Value;
use s2_resource::{rerl, FourCC, Resource};
use s2_vpk::{VpkArchive, VpkEntry};
use serde::Serialize;
use tauri::State;

use super::ability_data;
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
    /// The pack holds ability data that is not the game's of today, whatever effects it names.
    pub other_data: bool,
}

impl From<bool> for Omit {
    fn from(media: bool) -> Omit {
        Omit { media, ..Omit::default() }
    }
}

const SERVER: &str = "As far as Deadforge knows the server starts these effects, for the other players at least. It sends the number of the game's own file, which a game only looks up, so a new name may play in a match on your own PC, but most likely not on a real server. Put each file at the path of the game's effect it replaces:";
const IDLE: &str = "As far as Deadforge knows your game never starts these effects where your mod names them, so they would not play. Put each file at the path of the game's effect it replaces:";
const NOBODY: &str = "The game has no effects of these names, and Deadforge found nothing in your mod that starts them. Put each file at the path of the game's effect it replaces. Only an effect that your game itself starts from the ability data, such as a preview, can have a new name, and then your mod must hold the ability data with that name in it:";

fn scripts(v: &VpkArchive) -> impl Iterator<Item = VpkEntry<'_>> {
    v.entries().into_iter().filter(|e| is_script(e.path()))
}

fn is_script(path: &str) -> bool {
    path.starts_with("scripts/") && path.ends_with(".vdata_c")
}

fn read(file: &[u8]) -> Option<Value> {
    s2_resource::kv3::data_document(file, Default::default()).ok().map(|d| d.to_value())
}

/// The effects named anywhere in `text`, each as one word and as all of its string: a path may hold spaces.
fn mentioned(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    let part = |c: char| c.is_alphanumeric() || "_-./\\".contains(c);
    let mut all = Vec::new();
    for (i, x) in text.match_indices(".vpcf") {
        let (name, rest) = text.split_at(i + x.len());
        let more = rest.split(|c: char| !(c.is_alphanumeric() || "_-./".contains(c))).next().unwrap_or_default();
        if !["", "_c"].contains(&more.trim_end_matches('.')) {
            continue;
        }
        let word = name.rsplit(|c| !part(c)).next().unwrap_or_default();
        let string = name.rsplit(|c: char| "\"'`:".contains(c) || c.is_control()).next().unwrap_or_default().trim();
        all.push(compiled(word.trim_start_matches('/')));
        if string != word {
            all.push(compiled(string.trim_start_matches('/')));
        }
    }
    all
}

/// Where a regular expression at the start of `text` ends, on its line.
fn expression(text: &str) -> Option<usize> {
    let (mut set, mut taken) = (false, false);
    for (i, c) in text.char_indices().skip(1).take_while(|(_, c)| *c != '\n') {
        match c {
            _ if taken => taken = false,
            '\\' => taken = true,
            '[' => set = true,
            ']' => set = false,
            '/' if !set => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// A script, or a style, without its comments. What is not surely one stays.
fn without_comments(text: &str, style: bool) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        let before = out.chars().next_back().unwrap_or('\n');
        let word = if c == '/' { out.trim_end().chars().next_back() } else { None };
        let line = if style { word.is_none_or(|w| ";{}".contains(w)) } else { before.is_whitespace() || ";{}(),".contains(before) };
        let end = match quote {
            None if rest.starts_with("/*") => rest.get(2..).and_then(|r| r.find("*/")).map(|i| i + 4),
            None if rest.starts_with("//") && line => Some(rest.find('\n').unwrap_or(rest.len())),
            _ => None,
        };
        if let Some(end) = end {
            out.push(' ');
            rest = &rest[end..];
            continue;
        }
        // A slash where a value begins.
        let value = quote.is_none() && !style && c == '/' && !rest.starts_with("//") && word.is_none_or(|w| "(,=:[!&|?;{".contains(w));
        if let Some(end) = value.then(|| expression(rest)).flatten() {
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        match quote {
            Some(q) if c == q || (c == '\n' && q != '`') => quote = None,
            None if "\"'`".contains(c) => quote = Some(c),
            _ => {}
        }
        // What follows a backslash ends no string and starts no comment.
        let taken = c.len_utf8() + if c == '\\' { rest[1..].chars().next().map_or(0, char::len_utf8) } else { 0 };
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out
}

/// Every effect named in `v`, with the way to it.
fn named(v: &Value, way: &mut Vec<String>, out: &mut dyn FnMut(&[String], String)) {
    if let Some(s) = v.as_str().filter(|s| s.contains(".vpcf")) {
        out(way, compiled(s.rsplit(':').next().unwrap_or(s).trim_matches('"')));
        mentioned(s).into_iter().for_each(|p| out(way, p));
    }
    for (k, v) in v.as_object().unwrap_or_default() {
        way.push(k.clone());
        named(v, way, out);
        way.pop();
    }
    for (i, v) in v.as_array().unwrap_or_default().iter().enumerate() {
        way.push(format!("[{i}]"));
        named(v, way, out);
        way.pop();
    }
}

/// The effects that a file which is none names: a model, a clip, a layout. Not every kind lists them as resources, so each block is read.
fn started_by(path: &str, file: &[u8]) -> Vec<String> {
    let code = [".vjs_c", ".vts_c", ".vcss_c"].iter().any(|x| path.ends_with(x));
    let text = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        mentioned(&if code { without_comments(&text, path.ends_with(".vcss_c")).into() } else { text })
    };
    let Ok(res) = Resource::parse(file) else { return text(file) };
    let mut all = Vec::new();
    for (i, b) in res.blocks().iter().enumerate() {
        // The edit info says what the file was made from; the game does not start that.
        let Some(bytes) = res.block(i).filter(|_| ![FourCC::REDI, FourCC::RED2].contains(&b.kind)) else { continue };
        if b.kind == FourCC::RERL {
            all.extend(rerl::read(bytes).unwrap_or_default().iter().filter(|r| r.name.ends_with(".vpcf")).map(|r| compiled(&r.name)));
        } else if let Ok(d) = s2_kv3::decode(bytes) {
            named(&d.to_value(), &mut Vec::new(), &mut |_, effect| all.push(effect));
        } else {
            all.extend(text(bytes));
        }
    }
    all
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
        if let Some(name) = fields.values().map(|n| &n.name).find(gone) {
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
    let (mut client, mut idle_at) = (Vec::new(), BTreeMap::new());
    let mut script = |path: &str, file: &[u8]| {
        let Some(v) = (if path == ability_data::path() { ability_data::read(file).ok() } else { read(file) }) else { return };
        let mut starts = BTreeSet::new();
        if path == ability_data::path() {
            for s in ability_data::started(&v) {
                starts.insert(format!("{}/{}", s.ability, s.field));
                match s.idle {
                    None => client.push(s.file),
                    Some(why) => drop(idle_at.entry(s.file).or_insert_with(|| format!("{}, {}: {why}", s.ability, s.field))),
                }
            }
        }
        named(&v, &mut Vec::new(), &mut |way, effect| {
            if all_new.contains(&effect) && !starts.contains(&way.join("/")) {
                server.entry(effect).or_insert_with(|| way.join(", "));
            }
        });
    };
    made.iter().filter(|(p, _)| is_script(p)).for_each(|(p, b)| script(p, b));
    for e in own.iter().filter(|e| is_script(&game_path(e.path()))) {
        script(&game_path(e.path()), &layers.top().read(*e).map_err(|x| x.to_string())?);
    }
    play(&mut new, &all, client);

    // The slow part, only for what is left: other files of the mod, and names the game's own scripts give.
    let idle = |p: &str| [".vpcf_c", ".vtex_c", ".vsnd_c"].iter().any(|x| p.ends_with(x)) || is_script(p) || !p.ends_with("_c");
    if !new.is_empty() {
        play(&mut new, &all, made.iter().filter(|(p, _)| !idle(p)).flat_map(|(p, b)| started_by(p, b)));
        for e in own.iter().filter(|e| !idle(&game_path(e.path()))) {
            play(&mut new, &all, started_by(&game_path(e.path()), &layers.top().read(*e).map_err(|x| x.to_string())?));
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
    // One that something else starts plays all the same.
    idle_at.retain(|p, _| new.contains(p) && !server.contains_key(p));
    let below: BTreeSet<&String> = new.iter().flat_map(|p| all.get(p).into_iter().flatten().filter(move |c| *c != p)).collect();
    let nobody: Vec<&String> = new.iter().filter(|p| !server.contains_key(*p) && !idle_at.contains_key(*p)).collect();
    let first: Vec<&String> = nobody.iter().filter(|p| !below.contains(**p)).copied().collect();
    let nobody = if first.is_empty() && server.is_empty() && idle_at.is_empty() { nobody } else { first };
    let under = new.len() - new.iter().filter(|p| server.contains_key(*p) || idle_at.contains_key(*p) || nobody.contains(p)).count();
    let mut said = Vec::new();
    if !server.is_empty() {
        said.push(format!("{SERVER} {}.", listed(server.iter().map(|(p, by)| format!("{p} ({by})")).collect())));
    }
    if !idle_at.is_empty() {
        said.push(format!("{IDLE} {}.", listed(idle_at.iter().map(|(p, at)| format!("{p} ({at})")).collect())));
    }
    if !nobody.is_empty() {
        said.push(format!("{NOBODY} {}.", listed(nobody.into_iter().cloned().collect())));
    }
    if under > 0 {
        said.push(if under == 1 { "One more effect is started only by these.".into() } else { format!("{under} more effects are started only by these.") });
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

/// Whether two values are alike but for the effects they name.
fn same_but_effects(a: &Value, b: &Value) -> bool {
    let effect = |v: &Value| v.as_str().is_some_and(|s| s.is_empty() || s.contains(".vpcf"));
    match (a.as_object(), b.as_object(), a.as_array(), b.as_array()) {
        (Some(x), Some(y), ..) => x.len() == y.len() && x.iter().all(|(k, v)| b.get(k).is_some_and(|w| same_but_effects(v, w))),
        (_, _, Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same_but_effects(v, w)),
        _ => a == b || (effect(a) && effect(b)),
    }
}

/// Whether the pack holds ability data that differs from the game's in more than the effects: from before an update, or changed on purpose.
fn other_data(layers: &Arc<Layers>, edits: &Edits, only_edits: bool) -> bool {
    let path = ability_data::path();
    if layers.opened_game() || layers.top().get(path).is_none() || (only_edits && !edits.data_edits.contains_key(path)) {
        return false;
    }
    let view = view_of(layers.clone(), edits);
    let (Ok(now), Ok(game)) = (view.current(path), view.game(path)) else { return false };
    now[..] != game[..] && !matches!((ability_data::read(&now), ability_data::read(&game)), (Ok(a), Ok(b)) if same_but_effects(&a, &b))
}

/// What a pack goes without. Refuses one with effects the game never plays, unless they are to be left out.
pub fn omitted(layers: &Arc<Layers>, edits: &Edits, only_edits: bool, media: bool, leave_out: bool) -> Result<Omit, String> {
    let found = unplayed(layers, edits, only_edits)?;
    if !found.said.is_empty() && !leave_out {
        return Err(format!("Nothing was packed. {}", found.said));
    }
    Ok(Omit { media, effects: found.paths, other_data: other_data(layers, edits, only_edits) })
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

    use crate::ability_data::{
        self,
        tests::{data, every_field, placed, placed_in},
    };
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
        assert!(!said.contains(CHILD) && said.contains("One more effect is started only by these."), "{said}");
        assert!(said.contains("most likely not on a real server") && said.contains("(ice, m_ExplodeParticle)"), "{said}");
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
    fn every_effect_the_client_starts_may_have_a_new_name() {
        let refused = |field: &str, class: &str| {
            let own = (ability_data::path().to_owned(), placed(field, class, NEW));
            let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), own]);
            pack(&f, &h, false).err()
        };
        for (field, class) in every_field() {
            assert_eq!(refused(&field, class), None, "{field}");
        }
        let said = refused("m_Intrinsic/[0]/m_strParticleEffect", "modifier_viscous_goo_aura").unwrap();
        assert!(said.contains("real server") && said.contains("(ice, m_Intrinsic, [0], m_strParticleEffect)"), "{said}");
    }

    #[test]
    fn an_arc_of_an_ability_that_throws_nothing_is_refused_with_the_reason() {
        let own = (ability_data::path().to_owned(), placed_in(&[], "m_PreviewPathParticle", "a", NEW));
        let (f, h) = with(vec![(file(NEW), starting(&[CHILD])), (file(CHILD), effect([9, 0, 0])), own.clone()]);
        let said = pack(&f, &h, false).unwrap_err();
        assert!(said.contains("(ice, m_PreviewPathParticle: your game draws this arc only for") && !said.contains("found nothing"), "{said}");
        assert!(said.contains("One more effect"), "{said}");
        assert_eq!(pack(&f, &h, true).unwrap(), [ability_data::path()]);
        // Something else starts it.
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), (file(BOOM), starting(&[NEW])), own]);
        assert_eq!(pack(&f, &h, false).unwrap().len(), 3);
    }

    /// A compiled layout whose effect stands in its tree only.
    fn layout(name: &str) -> Vec<u8> {
        let mut f = s2_resource::ResourceBuf::new(3);
        let tree = data(&[("m_AST", &[("name", name)])]);
        f.push(s2_resource::FourCC::DATA, vec![0; 8]).unwrap();
        f.push(s2_resource::FourCC::LACO, s2_resource::Resource::parse(&tree).unwrap().data().unwrap().to_vec()).unwrap();
        f.encode()
    }

    #[test]
    fn a_layout_starts_the_effect_it_names() {
        let hud = |name: &str| ("panorama/layout/hud.vxml_c".to_owned(), layout(name));
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), hud(NEW)]);
        assert_eq!(pack(&f, &h, false).unwrap().len(), 2);
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), hud(ICE)]);
        assert!(pack(&f, &h, false).unwrap_err().contains("found nothing"));
        let text = r#"$.Play("s2r://particles/New.vpcf", 1); x('particles/a-b.vpcf_c')"#;
        assert_eq!(super::mentioned(text), ["particles/new.vpcf_c", "particles/a-b.vpcf_c"]);
        for other in ["particles/new.vpcfx", "particles/new.vpcf.bak", "particles/new.vpcf_cc", "particles/new.vpcf/a"] {
            assert!(super::mentioned(other).is_empty(), "{other}");
        }
        assert_eq!(super::mentioned("It is particles/new.vpcf.").first().unwrap(), "particles/new.vpcf_c");
    }

    /// A compiled script: its text is a block as it is.
    fn script(text: &str) -> (String, Vec<u8>) {
        let mut f = s2_resource::ResourceBuf::new(1);
        f.push(s2_resource::FourCC::DATA, text).unwrap();
        ("panorama/scripts/hud.vjs_c".into(), f.encode())
    }

    #[test]
    fn a_script_starts_what_it_names_outside_its_comments() {
        let packs = |name: &str, text: &str| {
            let (f, h) = with(vec![(file(name), effect([9, 0, 0])), script(text)]);
            pack(&f, &h, false).is_ok()
        };
        let spaced = "particles/my new.vpcf";
        assert!(packs(spaced, r#"$.Play("s2r://particles/my new.vpcf");"#));
        let (f, h) = with(vec![(file(spaced), effect([9, 0, 0])), ("panorama/layout/hud.vxml_c".into(), layout(spaced))]);
        assert!(pack(&f, &h, false).is_ok(), "the layout agrees");
        for text in ["// particles/new.vpcf", "a(); // 'particles/new.vpcf'\nb();", "/* x\n'particles/new.vpcf' */ a();"] {
            assert!(!packs(NEW, text), "{text}");
        }
        let kept = [
            "/* x */ a('s2r://particles/new.vpcf')",
            r#"a.replace(/\//g, "_"); b("particles/new.vpcf")"#,
            r#"a.replace(/["]/g, ""); b("s2r://particles/new.vpcf")"#,
            r#"a("/*"); b("particles/new.vpcf")"#,
            r#"a("it\"s // so", "particles/new.vpcf")"#,
            "a('//'); b('é particles/new.vpcf')",
            "s.split(/[/*]/); b('particles/new.vpcf')",
            "x = /a/*2; b('particles/new.vpcf') /* */",
            "x = a / b; c = d / e; b('particles/new.vpcf')",
        ];
        for text in kept {
            assert!(packs(NEW, text), "{text}");
        }
        let style = |text| super::mentioned(&super::without_comments(text, true)).len();
        assert_eq!(style("a { b: url( //x); c: url('particles/new.vpcf'); }"), 1);
        assert_eq!(style("a { b: 1; // particles/new.vpcf\n // particles/new.vpcf\n }"), 0);
    }

    #[test]
    fn the_edit_info_of_a_model_starts_nothing() {
        let model = |kind| {
            let tree = data(&[("a", &[("name", NEW)])]);
            let mut f = s2_resource::ResourceBuf::new(1);
            f.push(kind, s2_resource::Resource::parse(&tree).unwrap().data().unwrap().to_vec()).unwrap();
            let (d, h) = with(vec![(file(NEW), effect([9, 0, 0])), ("models/a.vmdl_c".into(), f.encode())]);
            pack(&d, &h, false).is_ok()
        };
        assert!(model(s2_resource::FourCC::DATA) && !model(s2_resource::FourCC::RED2) && !model(s2_resource::FourCC::REDI));
    }

    /// `cargo test -p deadlock-tool the_installed_layouts -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game"]
    fn the_installed_layouts_start_the_effects_they_name() {
        use s2_panorama::{File, Kind};
        let v = s2_vpk::VpkArchive::open(s2_testkit::Corpus::open().unwrap().install().game_vpk()).unwrap();
        let mut some = 0;
        for e in v.entries().into_iter().filter(|e| e.path().ends_with(".vxml_c")) {
            let bytes = v.read(e).unwrap();
            let old = super::started_by(e.path(), &bytes);
            let Some(first) = old.first() else { continue };
            some += 1;
            println!("{}: {old:?}", e.path());
            // The real file with only that name changed.
            let mut f = File::parse(&bytes, Kind::Layout).unwrap();
            let mut doc = s2_kv3::decode(f.block(s2_resource::FourCC::LACO).unwrap()).unwrap();
            let mut at = Vec::new();
            leaves(&doc.to_value(), &s2_kv3::Path::root(), &mut |p, s| {
                if super::mentioned(s).contains(first) {
                    at.push(p.clone());
                }
            });
            assert!(!at.is_empty());
            at.iter().for_each(|p| doc.set_str(p, NEW).unwrap());
            f.set_block(s2_resource::FourCC::LACO, doc.encode().unwrap()).unwrap();
            let made = f.to_bytes().unwrap();
            let (d, h) = with(vec![(file(NEW), effect([9, 0, 0])), (e.path().to_owned(), made)]);
            assert_eq!(pack(&d, &h, false).unwrap().len(), 2, "{}", e.path());
            let (d, h) = with(vec![(file(NEW), effect([9, 0, 0])), (e.path().to_owned(), bytes)]);
            assert!(pack(&d, &h, false).is_err(), "{}", e.path());
        }
        println!("{some} layouts");
        assert!(some >= 9);
    }

    fn leaves(v: &s2_kv3::Value, at: &s2_kv3::Path, out: &mut dyn FnMut(&s2_kv3::Path, &str)) {
        if let Some(s) = v.as_str() {
            out(at, s);
        }
        v.as_object().unwrap_or_default().iter().for_each(|(k, v)| leaves(v, &at.clone().key(k), out));
        v.as_array().unwrap_or_default().iter().enumerate().for_each(|(i, v)| leaves(v, &at.clone().index(i), out));
    }

    #[test]
    fn a_pack_says_that_its_ability_data_is_not_the_games_of_today() {
        let told = |f: &Files, h: &Harness, only: bool| {
            let out = f.0.join("told_dir.vpk");
            h.call("pack_vpk", json!({ "output": out, "onlyEdits": only })).ok()["other_data"].clone()
        };
        let (f, h) = with(vec![(file(NEW), effect([9, 0, 0])), abilities(NEW, BOOM)]);
        assert_eq!(told(&f, &h, false), Json::Null, "only an effect differs");
        // The game got another ability since.
        let now = data(&[("ice", &[(FIELD, ICE), ("m_ExplodeParticle", BOOM)]), ("later", &[(FIELD, ICE)])]);
        f.game(vec![(file(ICE), effect([1, 0, 0])), (file(BOOM), effect([2, 0, 0])), (ability_data::path().into(), now)]);
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        assert_eq!(told(&f, &h, false), json!(true));
        h.call("vfx_hide", json!({ "paths": [file(BOOM)] })).ok();
        assert_eq!(told(&f, &h, true), Json::Null, "that pack does not hold it");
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
