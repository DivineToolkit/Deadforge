//! Effects of the installed game: `cargo test -p dl-effect --release --test game -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, reason = "a test")]

use std::sync::Arc;
use std::time::Instant;

use dl_effect::info::{Origin, PartState, TableState};
use dl_effect::{Body, Effect, Files, Joint, Role, Tables};
use s2_testkit::Corpus;
use s2_vpk::VpkArchive;

const FIRST: &str = "particles/abilities/astro/astro_marksman_projectile_impact_flash.vpcf_c";
const SECOND: &str = "particles/abilities/disarm_projectile_impact_flash.vpcf_c";

/// The game's pack and the engine's below it.
struct Game([VpkArchive; 2]);

impl Files for Game {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let (pack, e) = self.0.iter().find_map(|p| Some((p, p.get(path)?))).ok_or("not found")?;
        pack.read(e).map_err(|e| e.to_string())
    }
    fn has(&self, path: &str) -> bool {
        self.0.iter().any(|p| p.get(path).is_some())
    }
}

fn game() -> (Arc<Game>, Tables) {
    let install = Corpus::open().unwrap().install().clone();
    let dll = std::fs::read(install.root().join("game/bin/win64/particles.dll")).unwrap();
    let packs = [install.game_vpk(), install.core_dir().join("pak01_dir.vpk")].map(|p| VpkArchive::open(p).unwrap());
    (Arc::new(Game(packs)), Tables::from_game(&dll).unwrap().of_build(install.client_version()))
}

#[test]
#[ignore = "reads the installed game"]
fn the_first_two_effects_are_exact() {
    let (files, tables) = game();
    for (path, drawn, lit) in [(FIRST, 1, false), (SECOND, 6, true)] {
        let mut e = Effect::open(path, files.clone(), Some(tables.clone()), None, Role::default()).unwrap();
        println!("{:#?}", e.info.renderers);
        assert_eq!(e.info.table.state, TableState::Verified);
        assert!(e.info.exact, "{path}: {:?} {:?}", e.info.lists, e.info.system);
        let s = e.play().unwrap().unwrap();
        let p = e.info.probe.unwrap();
        assert_eq!((p.most_drawn, p.lit), (drawn, lit), "{path}: {p:?}");
        println!("{path}: {p:?}, texture of {} bytes", s.texture(0, dl_effect::MOST_PIXELS).unwrap().len());
    }
}

/// The game's files with one of them gone.
struct Without(Arc<Game>, &'static str);

impl Files for Without {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        if path.contains(self.1) {
            Err("not found".into())
        } else {
            self.0.read(path)
        }
    }
    fn has(&self, path: &str) -> bool {
        !path.contains(self.1) && self.0.has(path)
    }
}

/// Its texture belongs to the material of a model.
#[test]
#[ignore = "reads the installed game"]
fn a_model_without_its_texture_is_not_exact() {
    const SPHERE: &str = "particles/abilities/fathom/fathom_ult_projectile_impact_sphere.vpcf_c";
    let (files, tables) = game();
    let open = |files: Arc<dyn Files>| Effect::open(SPHERE, files, Some(tables.clone()), None, Role::default()).unwrap().info;
    let (whole, gone) = (open(files.clone()), open(Arc::new(Without(files, "voronoi_stretched"))));
    let drawn = |i: &dl_effect::EffectInfo| i.lists.last().unwrap().parts.iter().map(|p| (p.state, p.reasons.clone())).collect::<Vec<_>>();
    println!("{} {:?}\n{} {:?}", whole.exact, drawn(&whole), gone.exact, drawn(&gone));
    assert!(whole.exact && !gone.exact);
    assert!(drawn(&gone).iter().any(|(s, r)| *s == PartState::About && r.iter().any(|r| r.contains("voronoi_stretched"))));
}

/// The numbers stay the same, a rule may not.
#[test]
#[ignore = "reads the installed game"]
fn a_changed_library_is_a_new_build() {
    let install = Corpus::open().unwrap().install().clone();
    let mut dll = std::fs::read(install.root().join("game/bin/win64/particles.dll")).unwrap();
    println!("{} {}", dll.len(), blake3::hash(&dll));
    assert_eq!(Tables::from_game(&dll).unwrap().state(), TableState::Verified);
    dll[0x1000] ^= 1;
    assert_eq!(Tables::from_game(&dll).unwrap().state(), TableState::NewBuild);
}

/// Adds a line to the file that `DL_EFFECT_LIST` names, to compare two runs.
fn note(how: &str, path: &str, drawn: usize) {
    use std::io::Write;
    if let Some(list) = std::env::var_os("DL_EFFECT_LIST") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(list).unwrap();
        writeln!(f, "{how} {} {path}", drawn > 0).unwrap();
    }
}

/// Every effect opens and gives a frame; what it costs is printed.
#[test]
#[ignore = "reads every effect of the installed game"]
fn every_effect_opens() {
    let (files, tables) = game();
    let paths: Vec<String> = files.0[0].entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vpcf_c")).collect();
    let (mut exact, mut whole, mut seen, mut far, mut slow, mut gone, mut busiest) =
        (0, 0, 0, 0, Vec::new(), std::collections::BTreeMap::new(), (0, String::new()));
    for path in &paths {
        let started = Instant::now();
        let mut e = Effect::open(path, files.clone(), Some(tables.clone()), None, Role::default()).unwrap_or_else(|e| panic!("{e}"));
        let s = e.play().unwrap_or_else(|e| panic!("{path}: {e}")).unwrap();
        s.frames(1, 1).unwrap_or_else(|e| panic!("{path}: {e}"));
        slow.push((started.elapsed().as_millis(), path));
        exact += usize::from(e.info.exact);
        let p = e.info.probe.unwrap();
        seen += usize::from(p.most_drawn > 0);
        far += usize::from(p.distance > 4.0 * p.fits || p.distance > 4000.0);
        note("alone", path, p.most_drawn);
        whole += usize::from(e.info.exact && p.most_drawn > 0);
        if p.most_drawn > busiest.0 {
            busiest = (p.most_drawn, path.clone());
        }
        for t in e.info.textures.iter().filter(|t| t.error.is_some()) {
            *gone.entry(format!("{}: {:?}", t.name, t.error)).or_insert(0) += 1;
        }
        for p in e.info.lists.iter().flat_map(|l| &l.parts).filter(|p| p.state == PartState::Missing) {
            assert!(!p.reasons.is_empty(), "{path}: {} is missing without a reason", p.class);
        }
    }
    slow.sort_unstable();
    slow.reverse();
    println!("{} effects, {exact} exact, {seen} draw something, {whole} both, {far} from far away; busiest {busiest:?}", paths.len());
    println!("median open {} ms, slowest {:?}", slow[slow.len() / 2].0, &slow[..5]);
    println!("{} textures not drawn: {gone:#?}", gone.len());
}

/// Every effect with children plays with them and can be told to end; its systems stand where the tree has them.
#[test]
#[ignore = "reads every effect of the installed game"]
fn every_effect_plays_with_what_it_starts() {
    let (files, tables) = game();
    let paths: Vec<String> = files.0[0].entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vpcf_c")).collect();
    let (mut exact, mut whole, mut seen, mut replaced, mut slow, mut most) = (0, 0, 0, Vec::new(), Vec::new(), 0);
    for path in &paths {
        let started = Instant::now();
        let mut j = Joint::open(path, files.clone(), Some(tables.clone()), None, Role::default()).unwrap_or_else(|e| panic!("{e}"));
        if j.info.members.len() < 2 {
            continue;
        }
        let tree = dl_effect::tree(path, &*files).unwrap();
        for m in &j.info.members {
            let at = m.place.iter().try_fold(&tree, |n, i| n.children.get(*i)).map(|n| n.at.path.as_str());
            if at != Some(m.path.as_str()) {
                replaced.push((path.clone(), m.path.clone()));
            }
        }
        let s = j.play().unwrap_or_else(|e| panic!("{path}: {e}")).unwrap();
        s.stop(Some(dl_effect::Stop { at: 20, how: dl_effect::Ending::Full })).unwrap();
        s.frames(40, 1).unwrap_or_else(|e| panic!("{path}: {e}"));
        slow.push((started.elapsed().as_millis(), path));
        most = most.max(j.info.members.len());
        whole += usize::from(j.info.counts.missing == 0);
        exact += usize::from(j.info.exact);
        let drawn = j.info.probe.unwrap().most_drawn;
        seen += usize::from(drawn > 0);
        note("together", path, drawn);
    }
    slow.sort_unstable();
    slow.reverse();
    println!("{} effects with children, up to {most} systems: {whole} without a missing part, {exact} exact, {seen} draw something", slow.len());
    println!("median open {} ms, slowest {:?}", slow[slow.len() / 2].0, &slow[..5]);
    println!("not the file the tree has: {replaced:?}");
}

/// Prints a number for the frames of some effects without control points: the same before and after a change of the app.
#[test]
#[ignore = "reads the installed game"]
fn frames_as_numbers() {
    let (files, tables) = game();
    let paths = files.0[0].entries().iter().map(|e| e.path().to_owned()).filter(|p| p.ends_with(".vpcf_c")).step_by(9);
    let mut shown = 0;
    for path in paths {
        let mut e = Effect::open(&path, files.clone(), Some(tables.clone()), None, Role::default()).unwrap();
        if !e.info.points.is_empty() || e.info.renderers.is_empty() {
            continue;
        }
        let s = e.play().unwrap().unwrap();
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for from in [1, 30, 90, 10] {
            for b in frame_bytes(&s.frames(from, 1).unwrap()) {
                hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        shown += 1;
        println!("{hash:016x} {path}");
    }
    println!("{shown} effects");
}

/// The batches of a reply with one frame.
fn frame_bytes(reply: &[u8]) -> &[u8] {
    &reply[40..]
}

/// Items whose effects a winter item uses too, and one of those effects.
const SHARED: [(&str, &str); 5] = [
    ("upgrade_ability_refresher", "items/tech_refresher"),
    ("upgrade_ability_power_shard", "items/tech_power_shard"),
    ("upgrade_health_regen_aura", "upgrades/healing_aura_buff"),
    ("upgrade_return_fire", "upgrades/reactive_armor_attacker_hit"),
    ("upgrade_trophy_collector", "upgrades/trophy_collector_earned"),
];

/// The page opens an effect that was picked at an item on the use of that item, so it has to be there.
#[test]
#[ignore = "reads the installed game"]
fn an_effect_that_items_share_keeps_the_use_of_each() {
    let (files, _) = game();
    let b = files.read("scripts/abilities.vdata_c").unwrap();
    let abilities = s2_resource::kv3::data_document(&b, Default::default()).unwrap().to_value();
    let place = |code: &str| abilities.as_object().unwrap().iter().position(|(k, _)| k == code);
    for (item, path) in SHARED {
        let uses = dl_effect::driving::uses([&abilities], &format!("particles/{path}.vpcf_c"));
        let by: Vec<&str> = uses.iter().map(|u| u.by.as_str()).collect();
        println!("{path}: {:?}", by.iter().map(|b| (*b, place(b))).collect::<Vec<_>>());
        assert!(by.contains(&item) && by.len() > 1, "{path}: {by:?}");
        let old = place(item);
        assert!(by.iter().filter(|b| **b != item).any(|b| place(b) > old), "{path}: no newer one");
    }
}

/// How many of the effects that the scripts name have points only the code places, and how many of those the rules fill.
#[test]
#[ignore = "reads the installed game"]
fn points_that_the_rules_fill() {
    let (files, _) = game();
    let scripts = ["abilities", "heroes", "npc_units", "misc", "modifiers", "generic_data", "explosion_types"].map(|n| {
        let b = files.read(&format!("scripts/{n}.vdata_c")).unwrap();
        s2_resource::kv3::data_document(&b, Default::default()).unwrap().to_value()
    });
    let named = dl_effect::driving::named(&scripts);
    let (mut all, mut open, mut filled, mut some, mut points, mut sure, mut kinds, mut left) =
        (0, 0, 0, 0, [0; 2], 0, std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    let mut over = std::collections::BTreeSet::new();
    for path in named.iter().filter(|p| files.has(p)) {
        let Ok(j) = Joint::open(path, files.clone(), None, None, Role::default()) else { continue };
        all += 1;
        let uses = dl_effect::driving::uses(&scripts, path);
        let filed: Vec<i64> = j.info.points.iter().filter(|p| p.from == Origin::File).map(|p| p.point).collect();
        if uses.iter().flat_map(|u| &u.sets).any(|s| s.over && s.point > 0 && s.at.iter().any(Option::is_some) && filed.contains(&s.point)) {
            over.insert(path);
        }
        let need: Vec<i64> = j.info.points.iter().filter(|p| p.from != Origin::File).map(|p| p.point).collect();
        if need.is_empty() {
            continue;
        }
        open += 1;
        let fills = |u: &dl_effect::driving::Use| need.iter().filter(|p| u.sets.iter().any(|s| s.point == **p && s.at.iter().any(Option::is_some))).count();
        let best = uses.iter().max_by_key(|u| fills(u));
        let n = best.map_or(0, &fills);
        (points[0], points[1]) = (points[0] + need.len(), points[1] + n);
        filled += usize::from(n == need.len());
        some += usize::from(n > 0 && n < need.len());
        sure += usize::from(n > 0 && best.is_some_and(|u| u.sets.iter().any(|s| s.sure)));
        let k = kinds.entry(format!("{:?}", best.map(|u| u.kind))).or_insert([0; 2]);
        (k[0], k[1]) = (k[0] + 1, k[1] + usize::from(n == need.len()));
        for p in need.iter().filter(|p| !best.is_some_and(|u| u.sets.iter().any(|s| s.point == **p))) {
            *left.entry(*p).or_insert(0) += 1;
        }
    }
    println!("{} named, {all} open; {open} have open points: {filled} filled, {some} in part ({sure} by a row that was read); {points:?} points", named.len());
    println!("by kind, all and filled: {kinds:?}\nleft by point: {left:?}\n{} effects whose file a rule overrides", over.len());
}

/// How many effects play on a hero, and for how many of them one makes a difference.
#[test]
#[ignore = "reads every effect of the installed game"]
fn effects_on_a_hero() {
    let (files, tables) = game();
    let body = Body::read(&files.read(&std::env::var("DL_EFFECT_HERO").expect("DL_EFFECT_HERO names a model")).unwrap()).unwrap();
    let (mut on, mut other, mut seen) = (0, 0, [0; 2]);
    for e in files.0[0].entries().iter().filter(|e| e.path().ends_with(".vpcf_c")) {
        let frames = |hero| {
            let mut j = Joint::open(e.path(), files.clone(), Some(tables.clone()), None, Role { by: None, on: hero }).unwrap();
            if !j.info.on_hero {
                return None;
            }
            let s = j.play().unwrap().unwrap();
            Some((j.info.probe.unwrap().most_drawn > 0, s.frames(20, 1).unwrap()))
        };
        let Some(without) = frames(None) else { continue };
        let with = frames(Some(&body)).unwrap();
        on += 1;
        other += usize::from(without.1 != with.1);
        note("hero", e.path(), usize::from(without.1 != with.1));
        (seen[0], seen[1]) = (seen[0] + usize::from(without.0), seen[1] + usize::from(with.0));
    }
    println!("{on} effects on a hero; {other} have another frame 20 with one; {seen:?} draw without and with");
}

/// The game without its snapshots.
struct Bare(Arc<Game>);

impl Files for Bare {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        if path.ends_with(".vsnap_c") {
            Err("not found".into())
        } else {
            self.0.read(path)
        }
    }
    fn has(&self, path: &str) -> bool {
        !path.ends_with(".vsnap_c") && self.0.has(path)
    }
}

/// How many effects come with a snapshot, and how many of them draw something only with it.
#[test]
#[ignore = "reads every effect of the installed game"]
fn effects_with_snapshots() {
    let (files, tables) = game();
    let bare = Arc::new(Bare(files.clone()));
    let body = std::env::var("DL_EFFECT_HERO").ok().map(|p| Body::read(&files.read(&p).unwrap()).unwrap());
    let (mut with, mut other, mut seen, mut lost) = (0, 0, [0; 2], std::collections::BTreeSet::new());
    for e in files.0[0].entries().iter().filter(|e| e.path().ends_with(".vpcf_c")) {
        let role = Role { by: None, on: body.as_ref() };
        let frames = |mut j: Joint| {
            let s = j.play().unwrap().unwrap();
            (j.info.probe.unwrap().most_drawn > 0, s.frames(20, 1).unwrap())
        };
        let without = Joint::open(e.path(), bare.clone(), Some(tables.clone()), None, role).unwrap();
        if !without.info.missing.iter().any(|m| m.ends_with(".vsnap_c")) {
            continue;
        }
        let whole = Joint::open(e.path(), files.clone(), Some(tables.clone()), None, role).unwrap();
        lost.extend(whole.info.missing.iter().filter(|m| m.ends_with(".vsnap_c")).cloned());
        let (a, b) = (frames(without), frames(whole));
        with += 1;
        other += usize::from(a.1 != b.1);
        (seen[0], seen[1]) = (seen[0] + usize::from(a.0), seen[1] + usize::from(b.0));
        note("snapshot", e.path(), usize::from(b.0 && !a.0));
    }
    println!("{with} effects with a snapshot; {other} have another frame 20 with it; {seen:?} draw without and with; not found: {lost:?}");
}

/// Nothing that follows a model or asks how large it is goes without an answer.
#[test]
#[ignore = "reads the installed game"]
fn effects_that_measure_or_follow_their_models() {
    let (files, tables) = game();
    let open = |path: &str| {
        let started = Instant::now();
        let mut j = Joint::open(path, files.clone(), Some(tables.clone()), None, Role::default()).unwrap();
        assert!(j.play().unwrap().is_some());
        println!("{path}: {:?}, {:?} in {:?}", j.info.system, j.info.probe, started.elapsed());
        assert!(!j.info.system.iter().any(|s| s.contains("size of the models")), "{path}: {:?}", j.info.system);
        assert!(!j.info.lowered.iter().any(|l| l.reason.contains("stays behind")), "{path}: {:?}", j.info.lowered);
    };
    for name in ["yamato/blink_travel", "yamato/yamato_decimate_travel", "bebop/bebop_hook", "familiar/familiar_tagalong_entity_rig", "lash/lash_flog_cast"] {
        open(&format!("particles/abilities/{name}.vpcf_c"));
    }
}

#[test]
#[ignore = "reads every effect of the installed game"]
fn the_index_says_how_emitters_look() {
    let (files, _) = game();
    let paths: Vec<String> = files.0[0].entries().iter().map(|e| e.path().to_string()).filter(|p| p.ends_with(".vpcf_c")).collect();
    let start = Instant::now();
    let read = dl_effect::read_entries(&paths, &*files, &|_| {});
    let read_for = start.elapsed();
    let i = dl_effect::Index::new(paths.into_iter().zip(read).collect());
    let all = start.elapsed();
    let count = |is: &dyn Fn(&dl_effect::Look) -> bool| i.files.iter().filter(|f| is(&f.look)).count();
    let distinct = i.files.iter().enumerate().filter(|(n, f)| f.alike as usize == *n).count();
    let anywhere = count(&|l| l.points.is_empty());
    println!(
        "{} files, {distinct} different, {anywhere} need no point, {} draw, {} glow, {read_for:?} read, {all:?} in all",
        i.files.len(),
        count(&|l| !l.kinds.is_empty()),
        count(&|l| l.glows)
    );
    assert!(distinct > 1000 && anywhere > 1000);
}
