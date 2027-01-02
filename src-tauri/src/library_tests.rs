//! Mods taken out of a made-up addons folder: no file of another mod, of a backup or of the creator goes with them.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::command_golden::harness::{Harness, Reply};
use super::creator_tests::{edit, effect, error, open, Files};
use super::install_tests::*;
use super::packing::tests::{ended, job_of};
use super::{extra, held, seams};

fn ask(h: &Harness, f: &Files, id: &str) -> Reply {
    h.call("library_remove", json!({ "dir": f.addons(), "id": id }))
}

fn remove(f: &Files, id: &str) -> Reply {
    ask(&Harness::new(), f, id)
}

fn bin(f: &Files) -> PathBuf {
    f.citadel().join("bin")
}

/// The mod stays where it is, with every other file, and the creator is told `why`.
fn stays(f: &Files, h: &Harness, id: &str, why: &str) {
    let there = || read_all(&[f.addons(), f.addons().join("_disabled"), bin(f)]);
    let before = there();
    let e = error(ask(h, f, id));
    assert!(e.contains(why) && e.contains("was not removed"), "{id}: {e}");
    assert!(there() == before, "{id}: moved although it was refused");
}

const PARTS: [(&str, [u8; 90], u16); 2] = [("a", [1; 90], 0), ("b", [2; 90], 1)];

fn split(dir: &Path, name: &str) -> PathBuf {
    a_mod_of(dir, name, &PARTS.map(|(n, b, at)| (n, b.to_vec(), at)), true)
}

#[test]
fn a_removed_mod_goes_to_the_bin_with_its_parts() {
    let _alone = held(&seams::ALONE);
    for off in [false, true] {
        let f = Files::new();
        let (on, away) = (f.addons(), f.addons().join("_disabled"));
        let (here, there) = if off { (&away, &on) } else { (&on, &away) };
        split(here, "pak05_dir.vpk");
        // The same number in the other folder, and a neighbour.
        a_mod_of(there, "pak05_dir.vpk", &[("z", vec![9; 50], 0)], true);
        split(here, "pak06_dir.vpk");
        let before = read_all(&[on.clone(), away.clone()]);
        let id = if off { "_disabled/pak05_dir.vpk" } else { "pak05_dir.vpk" };
        assert_eq!(remove(&f, id).ok(), &Value::Null);
        let gone = ["pak05_000.vpk", "pak05_001.vpk", "pak05_dir.vpk"];
        assert_eq!(files_in(&bin(&f)), gone);
        for (p, bytes) in before {
            let went = p.parent() == Some(here) && gone.contains(&p.file_name().unwrap().to_str().unwrap());
            let now = if went { bin(&f).join(p.file_name().unwrap()) } else { p.clone() };
            assert!(std::fs::read(&now).unwrap() == bytes && p.exists() != went, "{}", p.display());
        }
        assert_eq!(error(remove(&f, id)), format!("{id}: not found in the addons folder"));
    }
}

#[test]
fn a_part_that_a_renamed_list_uses_too_is_not_removed() {
    let _alone = held(&seams::ALONE);
    let files = [("a", vec![1u8; 500], 0u16), ("b", vec![2; 300], 0)];
    for (n, sums) in [(1, true), (1, false), (2, true)] {
        let f = Files::new();
        let on = f.addons();
        let theirs = on.join("pak05_dir.vpk.off");
        std::fs::rename(a_mod_of(&on, "pak05_dir.vpk", &files[..n], sums), &theirs).unwrap();
        a_mod_of(&on, "pak05_dir.vpk", &files, true);
        if n == 1 {
            stays(&f, &Harness::new(), "pak05_dir.vpk", r"addons\pak05_dir.vpk.off may need it too");
        } else {
            // A copy of the same list can take its place.
            let e = error(remove(&f, "pak05_dir.vpk"));
            assert!(e.contains("is in the Recycle Bin") && e.contains(r"addons\pak05_000.vpk (addons\pak05_dir.vpk.off may need it too)"), "{e}");
            assert_eq!((files_in(&on), files_in(&bin(&f))), (vec!["pak05_000.vpk".into(), "pak05_dir.vpk.off".into()], vec!["pak05_dir.vpk".into()]));
        }
        std::fs::rename(theirs, on.join("pak05_dir.vpk")).unwrap();
        assert_eq!(read_in(&on.join("pak05_dir.vpk"), "a"), Some(vec![1; 500]));
    }
}

/// The backup is of the mod itself, or of one that another mod in one file took the place of.
#[test]
fn a_part_that_a_backup_lists_stays() {
    let _alone = held(&seams::ALONE);
    for same in [true, false] {
        let f = Files::new();
        let on = f.addons();
        let pak = split(&on, "pak05_dir.vpk");
        std::fs::copy(&pak, on.join("pak05_dir.vpk.bak")).unwrap();
        if !same {
            downloaded(&f, "pak05_dir.vpk");
        }
        let r = remove(&f, "pak05_dir.vpk");
        if same {
            let e = error(r);
            assert!(e.contains(r"addons\pak05_001.vpk (addons\pak05_dir.vpk.bak may need it too)"), "{e}");
        } else {
            r.ok();
        }
        assert_eq!(files_in(&on), ["pak05_000.vpk", "pak05_001.vpk", "pak05_dir.vpk.bak"]);
        std::fs::rename(on.join("pak05_dir.vpk.bak"), &pak).unwrap();
        assert!(PARTS.iter().all(|(n, b, _)| read_in(&pak, n) == Some(b.to_vec())));
    }
}

/// Another mod lost its part, and this one has the same: under its number in the other folder, or under any.
#[test]
fn a_part_that_a_torn_mod_waits_for_stays() {
    let _alone = held(&seams::ALONE);
    for (off, name) in [(true, "pak05_dir.vpk"), (false, "pak09_dir.vpk")] {
        let f = Files::new();
        let dir = if off { f.addons().join("_disabled") } else { f.addons() };
        let theirs = split(&dir, name);
        for n in ["000", "001"] {
            std::fs::remove_file(dir.join(name.replace("dir", n))).unwrap();
        }
        split(&f.addons(), "pak05_dir.vpk");
        let e = error(remove(&f, "pak05_dir.vpk"));
        assert!(e.contains("is in the Recycle Bin, but") && e.contains(&format!("{name} may need it too")), "{e}");
        assert_eq!(files_in(&bin(&f)), ["pak05_dir.vpk"]);
        assert!(f.addons().join("pak05_000.vpk").is_file() && f.addons().join("pak05_001.vpk").is_file() && theirs.is_file());
    }
}

#[test]
fn a_file_that_only_has_the_name_of_a_part_stays() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    split(&on, "pak05_dir.vpk");
    // One that was appended to, one of another mod, and some with a name of their own.
    std::fs::write(on.join("pak05_000.vpk"), [[1; 90], [3; 90]].concat()).unwrap();
    for (n, b) in [("pak05_001.vpk", [7; 90].as_slice()), ("pak05_002.vpk", b"mine"), ("pak05_0.vpk", &[1; 90]), ("pak05_notes.vpk", b"mine")] {
        std::fs::write(on.join(n), b).unwrap();
    }
    let e = error(remove(&f, "pak05_dir.vpk"));
    let told = [
        r"addons\pak05_000.vpk (there is more in it than the mod lists)",
        r"addons\pak05_001.vpk (it is damaged, or not what the mod lists)",
        r"addons\pak05_002.vpk (the mod does not list it)",
        r"addons\pak05_0.vpk (the",
    ];
    assert!(told.iter().all(|t| e.contains(t)), "{e}");
    assert_eq!(files_in(&bin(&f)), ["pak05_dir.vpk"]);
    assert_eq!(files_in(&on), ["pak05_0.vpk", "pak05_000.vpk", "pak05_001.vpk", "pak05_002.vpk", "pak05_notes.vpk"]);
    // Without checksums nothing is certain.
    a_mod_of(&on, "pak06_dir.vpk", &[("a", vec![1; 90], 0)], false);
    let e = error(remove(&f, "pak06_dir.vpk"));
    assert!(e.contains(r"addons\pak06_000.vpk (the mod lists no checksums to prove that it is its own)"), "{e}");
    assert!(on.join("pak06_000.vpk").is_file());
}

#[test]
fn a_pack_over_another_mod_is_not_removed_before_that_mod_is_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let bak = f.addons().join("pak05_dir.vpk.bak");
    assert!(std::fs::read(&bak).unwrap() == theirs);
    let h = Harness::new();
    stays(&f, &h, "pak05_dir.vpk", "pak05_dir.vpk.bak. Press \"Put back\" on that file first");
    // As the creator is told to do.
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    h.call("backup_restore", json!({ "pak": "pak05_dir.vpk", "backup": "pak05_dir.vpk.bak" })).ok();
    ask(&h, &f, "pak05_dir.vpk").ok();
    assert!(std::fs::read(bin(&f).join("pak05_dir.vpk")).unwrap() == theirs && std::fs::read(&bak).unwrap() == theirs);
    assert!(held(&h.state().packed).is_empty(), "it is still noted");
}

/// Our own earlier packs hold nobody up, and where no mod was, there is nothing to put back.
#[test]
fn a_pack_over_nothing_but_our_own_packs_is_removed() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let path = with_effect(&f, "one_dir.vpk");
    for color in [10, 20] {
        let h = Harness::new();
        open(&h, &f, &path);
        let recolor = json!({ "mode": "pick", "color": [color, 20, 200], "keepBrightness": false });
        edit(&h, "vfx_apply", json!({ "paths": ["particles/hat.vpcf_c"], "recolor": recolor })).ok();
        h.call("edits_save", json!({ "replace": true })).ok();
        h.call("test_in_game", json!({ "name": "pak05_dir.vpk", "launch": false })).ok();
    }
    let kept = files_in(&f.addons()).into_iter().filter(|n| n.contains(".bak")).collect::<Vec<_>>();
    assert!(!kept.is_empty());
    remove(&f, "pak05_dir.vpk").ok();
    assert_eq!(files_in(&f.addons()), kept);
}

#[test]
fn a_pack_that_is_off_says_where_the_mod_under_it_is() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, theirs) = downloaded(&f, "pak05_dir.vpk");
    installed(&f, &pak);
    let h = Harness::new();
    let id = toggle(&h, &f, "pak05_dir.vpk", false);
    let e = error(ask(&h, &f, &id));
    assert!(e.contains("is in the Recycle Bin") && e.contains("pak05_dir.vpk.bak (it may be the mod that was under this pack)"), "{e}");
    assert!(std::fs::read(f.addons().join("pak05_dir.vpk.bak")).unwrap() == theirs);
}

#[test]
fn a_torn_mod_goes_with_what_is_surely_its_own() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off) = (f.addons(), f.addons().join("_disabled"));
    split(&on, "pak05_dir.vpk");
    std::fs::create_dir_all(&off).unwrap();
    std::fs::rename(on.join("pak05_001.vpk"), off.join("pak05_001.vpk")).unwrap();
    assert!(torn_mods(&f)[0].2);
    {
        let _game = Game::started(10);
        stays(&f, &Harness::new(), "pak05_dir.vpk", "Deadlock is running");
    }
    remove(&f, "pak05_dir.vpk").ok();
    assert_eq!((all_files(&f), files_in(&bin(&f)).len()), ([vec![], vec![]], 3));

    // Another list may need the part that lies elsewhere.
    split(&on, "pak05_dir.vpk");
    std::fs::rename(on.join("pak05_001.vpk"), off.join("pak05_001.vpk")).unwrap();
    std::fs::copy(on.join("pak05_dir.vpk"), off.join("pak05_dir.vpk.off")).unwrap();
    let e = error(remove(&f, "pak05_dir.vpk"));
    assert!(e.contains(r"addons\_disabled\pak05_001.vpk") && e.contains("may need it too"), "{e}");
    assert_eq!(all_files(&f)[1], ["pak05_001.vpk", "pak05_dir.vpk.off"]);
}

/// Its part is nowhere, or the mod itself does not open any more.
#[test]
fn a_mod_that_is_not_whole_can_be_removed() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    split(&on, "pak05_dir.vpk");
    std::fs::remove_file(on.join("pak05_001.vpk")).unwrap();
    remove(&f, "pak05_dir.vpk").ok();
    assert_eq!(files_in(&on), [""; 0]);
    split(&on, "pak06_dir.vpk");
    std::fs::write(on.join("pak06_dir.vpk"), "no mod").unwrap();
    let e = error(remove(&f, "pak06_dir.vpk"));
    assert!(e.contains(r"addons\pak06_000.vpk (the mod is damaged, so whose it is can't be told)"), "{e}");
    assert_eq!(files_in(&on), ["pak06_000.vpk", "pak06_001.vpk"]);
}

#[test]
fn an_open_mod_is_not_removed() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    let h = Harness::new();
    open(&h, &f, &pak);
    stays(&f, &h, "pak05_dir.vpk", "is the mod you have open");
    // Another Deadforge has its saves.
    let dir = extra::save_dir_for(&pak);
    let locks = dir.parent().unwrap().parent().unwrap().join("locks");
    std::fs::create_dir_all(&locks).unwrap();
    let other = std::fs::File::create(locks.join(format!("{}.lock", dir.file_name().unwrap().to_str().unwrap()))).unwrap();
    other.lock().unwrap();
    stays(&f, &Harness::new(), "pak05_dir.vpk", "Another Deadforge");
    drop(other);
    open(&h, &f, &with_effect(&f, "one_dir.vpk"));
    ask(&h, &f, "pak05_dir.vpk").ok();
}

#[test]
fn a_running_game_keeps_the_mods_it_may_have_open() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    downloaded(&f, "pak05_dir.vpk");
    split(&f.addons().join("_disabled"), "pak06_dir.vpk");
    let _game = Game::started(10);
    stays(&f, &Harness::new(), "pak05_dir.vpk", "Deadlock is running");
    // It loads none that is off.
    remove(&f, "_disabled/pak06_dir.vpk").ok();
    assert_eq!(files_in(&bin(&f)), ["pak06_000.vpk", "pak06_001.vpk", "pak06_dir.vpk"]);
}

/// Another program has the list or a part open.
#[test]
fn a_mod_with_a_file_that_is_open_elsewhere_stays_whole() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let pak = split(&f.addons(), "pak05_dir.vpk");
    for n in ["pak05_dir.vpk", "pak05_000.vpk", "pak05_001.vpk"] {
        let _open = hold(&f.addons().join(n));
        stays(&f, &Harness::new(), "pak05_dir.vpk", &format!(r"addons\{n}"));
    }
    // It is opened when the list is gone already: no list is left without its parts.
    let (part, mut n) = (f.addons().join("pak05_001.vpk"), 0);
    let mut open = Vec::new();
    let steps = at_each_step(move || {
        n += 1;
        if n == 2 {
            open.push(hold(&part));
        }
    });
    let e = error(remove(&f, "pak05_dir.vpk"));
    drop(steps);
    assert!(e.starts_with("pak05_dir.vpk is in the Recycle Bin, but these files stayed where they are: addons\\pak05_001.vpk ("), "{e}");
    assert_eq!((files_in(&f.addons()), pak.exists()), (vec!["pak05_001.vpk".to_string()], false));
}

#[test]
fn only_a_mod_of_the_library_is_removed() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    split(&on, "pak05_dir.vpk");
    let (pak, _) = downloaded(&f, "pak07_dir.vpk");
    std::fs::rename(&pak, on.join("pak07_dir.vpk.bak")).unwrap();
    let before = read_all(&[on.clone(), f.citadel()]);
    let whole = on.join("pak05_dir.vpk").display().to_string();
    for id in
        ["../pak01_dir.vpk", "_disabled/../pak05_dir.vpk", "pak05_000.vpk", "pak07_dir.vpk.bak", "./pak05_dir.vpk", "/pak05_dir.vpk", "", "_disabled", &whole]
    {
        error(remove(&f, id));
    }
    assert!(read_all(&[on, f.citadel()]) == before && !bin(&f).exists());
}

/// Only files of the mod go, all of them to the bin, and every other list keeps the parts it had.
#[test]
fn random_removals_lose_no_byte_and_tear_no_other_mod() {
    let _alone = held(&seams::ALONE);
    let mut dice = Dice(0x1d3a_77c4_90be_2f61);
    let (mut gone, mut partly, mut refused) = (0, 0, 0);
    let h = Harness::new();
    for world in 0..150 {
        let f = Files::new();
        let dirs = [f.addons(), f.addons().join("_disabled")];
        std::fs::create_dir_all(&dirs[1]).unwrap();
        let mods = random_mods(&f, &dirs, &mut dice);
        for step in 0..3 {
            let before = read_all(&dirs);
            let paks: Vec<_> = before.iter().filter(|(p, _)| p.to_str().unwrap().ends_with("_dir.vpk")).collect();
            if paks.is_empty() {
                break;
            }
            let (pak, list) = paks[dice.roll(paks.len() as u64) as usize];
            let name = pak.file_name().unwrap().to_str().unwrap();
            let id = if pak.parent() == Some(&dirs[1]) { format!("_disabled/{name}") } else { name.to_string() };
            let _ = std::fs::remove_dir_all(bin(&f));
            let r = ask(&h, &f, &id);
            let (after, binned) = (read_all(&dirs), read_all(&[bin(&f)]));
            let at = format!(
                "world {world}, step {step}, {id}: {:?}, now {:?}",
                before.iter().map(|b| &b.0).collect::<Vec<_>>(),
                after.iter().map(|b| &b.0).collect::<Vec<_>>()
            );
            *(match (matches!(r, Reply::Err(_)), pak.exists()) {
                (false, false) => &mut gone,
                (true, false) => &mut partly,
                (true, true) => &mut refused,
                (false, true) => panic!("it is still there: {at}"),
            }) += 1;
            assert!(!pak.exists() || before == after, "moved although it was refused: {at}");
            let bytes = |all: &[&[(PathBuf, Vec<u8>)]]| {
                let mut b: Vec<_> = all.iter().flat_map(|a| a.iter().map(|x| x.1.clone())).collect();
                b.sort();
                b
            };
            assert!(after.iter().all(|a| before.contains(a)) && bytes(&[&before]) == bytes(&[&after, &binned]), "bytes were lost: {at}");
            for (p, data) in before.iter().filter(|b| b.0 != *pak && !after.contains(b)) {
                assert!(mods.iter().any(|m| m.list == *list && m.parts.iter().any(|(_, d)| data == d)), "{} is not its own: {at}", p.display());
                assert!(!mods.iter().any(|m| m.list != *list && m.waits_for(&before, p, data)), "{} was taken from another mod: {at}", p.display());
            }
            // A list of any name, also a backup, and also another copy of the one that went.
            for (p, b) in after.iter() {
                for (n, data) in mods.iter().filter(|m| m.list == *b).flat_map(|m| &m.parts) {
                    let part = p.with_file_name(format!("{}_{n:03}.vpk", &p.file_name().unwrap().to_str().unwrap()[..5]));
                    let has = |all: &[(PathBuf, Vec<u8>)]| all.iter().any(|(q, x)| *q == part && x.starts_with(data));
                    assert!(!has(&before) || has(&after), "{} lost a part: {at}", p.display());
                }
            }
        }
    }
    assert!(gone > 100 && partly > 50 && refused > 20, "{gone} {partly} {refused}");
}

/// The effect of a downloaded mod is read from the bin as it was.
#[test]
fn a_mod_in_the_bin_can_be_put_back() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (pak, _) = downloaded(&f, "pak05_dir.vpk");
    remove(&f, "pak05_dir.vpk").ok();
    std::fs::rename(bin(&f).join("pak05_dir.vpk"), &pak).unwrap();
    assert_eq!(read_in(&pak, "hat"), Some(effect([200, 40, 0])));
}

// ---- Adding

fn add(h: &Harness, f: &Files, files: &[&Path]) -> Value {
    h.call("library_add", json!({ "dir": f.addons(), "files": files })).ok().clone()
}

/// A folder for what was downloaded.
fn downloads(f: &Files) -> PathBuf {
    let d = f.0.join("downloads");
    std::fs::create_dir_all(d.join("test-saves")).unwrap();
    d
}

fn vpk(p: &Path, files: &[(&str, Vec<u8>)]) -> PathBuf {
    s2_vpk::write_vpk(p, &files.iter().map(|(n, b)| (n.to_string(), b.clone())).collect::<Vec<_>>()).unwrap();
    p.to_path_buf()
}

/// Adds them, and sees that every file there was is there as it was, and that no copy is left.
fn add_only(f: &Files, files: &[&Path]) -> Value {
    let there = || read_all(&[f.addons(), f.addons().join("_disabled"), downloads(f), bin(f)]);
    let before = there();
    let said = add(&Harness::new(), f, files);
    let after = there();
    assert!(before.iter().all(|b| after.contains(b)), "a file changed or went");
    assert!(!after.iter().any(|(p, _)| p.to_str().unwrap().contains(".adding")));
    let new = said["added"].as_array().unwrap().len();
    assert!(new > 0 || after.len() == before.len(), "refused, but something was added: {said}");
    said
}

fn why_not(f: &Files, file: &Path) -> String {
    let said = add_only(f, &[file]);
    assert_eq!((said["added"].as_array().unwrap().len(), said["refused"].as_array().unwrap().len()), (0, 1), "{said}");
    said["refused"][0].as_str().unwrap().to_string()
}

#[test]
fn mods_of_any_name_are_added_under_free_numbers() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, dl) = (f.addons(), downloads(&f));
    downloaded(&f, "pak01_dir.vpk");
    let hat = vpk(&dl.join("Cool hat.vpk"), &[("a.txt", vec![1; 3000])]);
    let inside = a_mod_of(&f.0.join("zipped").join("addons"), "pak07_dir.vpk", &[("z", vec![7; 70], 0)], true);
    let zip = dl.join("Coat.zip");
    Harness::new().call("library_export", json!({ "dir": inside.parent(), "id": "pak07_dir.vpk", "output": zip })).ok();
    std::fs::write(dl.join("notes.vpk"), "no mod").unwrap();
    std::fs::write(dl.join("old.zip"), "no zip").unwrap();
    let said = add_only(&f, &[&hat, &dl.join("notes.vpk"), &zip, &dl.join("old.zip")]);
    let added = json!([{ "id": "pak02_dir.vpk", "from": "Cool hat.vpk", "note": null }, { "id": "pak03_dir.vpk", "from": "Coat.zip", "note": null }]);
    assert_eq!(said["added"], added);
    assert_eq!(said["refused"][0], "notes.vpk was not added. It is no VPK file, it only has the name of one.");
    assert_eq!(said["refused"][1], "old.zip was not added. This is not a zip file, or it is cut off.");
    assert!(std::fs::read(on.join("pak02_dir.vpk")).unwrap() == std::fs::read(&hat).unwrap());
    assert_eq!(read_in(&on.join("pak03_dir.vpk"), "z"), Some(vec![7; 70]));
    assert_eq!(why_not(&f, &hat), "Cool hat.vpk was not added. It is in your library already, as pak02_dir.vpk.");
    toggle(&Harness::new(), &f, "pak03_dir.vpk", false);
    assert_eq!(why_not(&f, &zip), "Coat.zip was not added. It is in your library already, as pak03_dir.vpk, turned off.");
}

#[test]
fn a_mod_in_several_files_is_added_whole_or_not_at_all() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let dl = downloads(&f);
    let hat = a_mod_of(&dl, "hat_dir.vpk", &[("a", vec![1; 90], 0), ("b", vec![2; 90], 3), ("c", vec![3; 90], 3)], true);
    let part = dl.join("hat_003.vpk");
    // Gone, cut off after its first file, and another mod's.
    let whole = std::fs::read(&part).unwrap();
    for bad in [None, Some(&whole[..100]), Some([9; 180].as_slice())] {
        std::fs::remove_file(&part).unwrap();
        bad.into_iter().for_each(|b| std::fs::write(&part, b).unwrap());
        assert_eq!(why_not(&f, &hat), "hat_dir.vpk was not added. It comes in several files, and these are not beside it or damaged: hat_003.vpk.");
        std::fs::write(&part, &whole).unwrap();
    }
    std::fs::copy(&hat, dl.join("Hat.vpk")).unwrap();
    assert!(why_not(&f, &dl.join("Hat.vpk")).contains("only found when its name ends in _dir.vpk"));
    let said = add_only(&f, &[&hat]);
    assert_eq!((&said["added"][0]["id"], &said["added"][0]["note"]), (&json!("pak01_dir.vpk"), &Value::Null));
    assert_eq!(files_in(&f.addons()), ["pak01_000.vpk", "pak01_003.vpk", "pak01_dir.vpk"]);
    assert!(["a", "b", "c"].iter().zip(1..).all(|(n, b)| read_in(&f.addons().join("pak01_dir.vpk"), n) == Some(vec![b; 90])));
}

/// A number is not free while anything goes by it: a mod that is off or renamed, a part, a backup or saved changes.
#[test]
fn a_new_mod_gets_no_number_that_something_is_kept_for() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, off, dl) = (f.addons(), f.addons().join("_disabled"), downloads(&f));
    std::fs::create_dir_all(&off).unwrap();
    for (d, n) in [(&on, "PAK01_dir.vpk"), (&off, "pak02_dir.vpk"), (&on, "pak03_004.vpk"), (&on, "pak04_dir.vpk.bak"), (&off, "local-1_pak05_dir.vpk.off")] {
        std::fs::write(d.join(n), n).unwrap();
    }
    for p in [on.join("pak06_dir.vpk"), off.join("pak07_dir.vpk")] {
        std::fs::create_dir_all(extra::save_dir_for(&p)).unwrap();
    }
    let said = add_only(&f, &[&vpk(&dl.join("a.vpk"), &[("a", vec![1])])]);
    assert_eq!(said["added"][0]["id"], "pak08_dir.vpk");
    // When nothing else is left, one without a pak will do.
    for n in 9..=99 {
        std::fs::write(on.join(format!("pak{n:02}_dir.vpk")), "x").unwrap();
    }
    let said = add_only(&f, &[&vpk(&dl.join("b.vpk"), &[("b", vec![1])])]);
    assert_eq!(said["added"][0]["id"], "pak04_dir.vpk");
    for n in 5..=7 {
        std::fs::write(off.join(format!("pak{n:02}_000.vpk")), "x").unwrap();
    }
    assert_eq!(why_not(&f, &vpk(&dl.join("c.vpk"), &[("c", vec![1])])), "c.vpk was not added. Every number from 01 to 99 is taken. Remove a mod first.");
}

/// Somebody's file gets the name before the part or the list of the new mod is moved there.
#[test]
fn a_new_mod_writes_over_no_file_that_lands_in_between() {
    let _alone = held(&seams::ALONE);
    for (at, name) in [(0, "pak01_000.vpk"), (1, "pak01_dir.vpk")] {
        let f = Files::new();
        let hat = split(&downloads(&f), "hat_dir.vpk");
        let steps = lands_at(at, &f.addons().join(name), b"somebody's file");
        let said = add(&Harness::new(), &f, &[&hat]);
        drop(steps);
        assert_eq!(said["added"][0]["id"], "pak02_dir.vpk", "{said}");
        assert!(std::fs::read(f.addons().join(name)).unwrap() == b"somebody's file");
        assert_eq!(files_in(&f.addons()), [name, "pak02_000.vpk", "pak02_001.vpk", "pak02_dir.vpk"]);
    }
}

#[test]
fn mods_without_checksums_are_told_apart_by_their_bytes() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (one, two) = (downloads(&f).join("one"), downloads(&f).join("two"));
    for (d, b) in [(&one, 1), (&two, 2)] {
        a_mod_of(d, "hat_dir.vpk", &[("a", vec![b; 90], 0)], false);
    }
    let said = add(&Harness::new(), &f, &[&one.join("hat_dir.vpk"), &two.join("hat_dir.vpk"), &two.join("hat_dir.vpk")]);
    assert_eq!((said["added"].as_array().unwrap().len(), said["refused"].as_array().unwrap().len()), (2, 1), "{said}");
    assert!(said["refused"][0].as_str().unwrap().contains("as pak02_dir.vpk"), "{said}");
    assert_eq!(read_in(&f.addons().join("pak02_dir.vpk"), "a"), Some(vec![2; 90]));
}

/// A download that broke off stays out. Copies of it that came in before are told, and stay.
#[test]
fn a_mod_that_is_cut_off_is_told_and_never_deleted() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let (on, dl) = (f.addons(), downloads(&f));
    let hat = vpk(&dl.join("Hat.vpk"), &[("a.txt", vec![1; 5000]), ("b.txt", vec![2; 5000])]);
    let bytes = std::fs::read(&hat).unwrap();
    for (n, b, why) in [
        ("cut.vpk", &bytes[..bytes.len() - 1], "cut.vpk was not added. The end of the file is missing. Download it again."),
        ("empty.vpk", &[], "empty.vpk was not added. The file is empty."),
        ("start.vpk", &bytes[..20], "start.vpk was not added. It is cut off or damaged, so it does not open"),
    ] {
        std::fs::write(dl.join(n), b).unwrap();
        let said = why_not(&f, &dl.join(n));
        assert!(said.starts_with(why), "{said}");
    }
    std::fs::create_dir_all(on.join("_disabled")).unwrap();
    for n in ["pak01_dir.vpk", "_disabled/pak02_dir.vpk"] {
        std::fs::write(on.join(n), &bytes[..bytes.len() - 4000]).unwrap();
    }
    let said = add_only(&f, &[&hat]);
    let note = "The copy you had, pak01_dir.vpk, is not whole. Remove it. The copy you had, pak02_dir.vpk, turned off, is not whole. Remove it.";
    assert_eq!(said["added"], json!([{ "id": "pak03_dir.vpk", "from": "Hat.vpk", "note": note }]));
    // As long as it should be, but not what it was.
    let mut odd = std::fs::read(vpk(&dl.join("Odd.vpk"), &[("o.txt", vec![1; 5000])])).unwrap();
    let at = odd.len() - 3000;
    odd[at] ^= 0xff;
    std::fs::write(dl.join("Odd.vpk"), odd).unwrap();
    let said = add_only(&f, &[&dl.join("Odd.vpk")]);
    assert_eq!(said["added"][0]["note"], "One file in it is not as its maker packed it. If it looks wrong in the game, download it again.");
}

#[test]
fn copies_that_a_crash_left_are_cleaned_up() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let on = f.addons();
    let ours = [".adding-12-0_dir.vpk", ".adding-12-0_003.vpk"];
    let others = [".adding-12-1_dir.vpk", ".adding-x-0_dir.vpk", ".adding-12-0_dir.vpk.bak", ".adding-notes.txt", ".adding-1-2_list.vpk"];
    for n in ours.iter().chain(&others) {
        std::fs::write(on.join(n), n).unwrap();
        if *n != others[0] {
            let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
            std::fs::File::options().write(true).open(on.join(n)).unwrap().set_modified(old).unwrap();
        }
    }
    add(&Harness::new(), &f, &[&vpk(&downloads(&f).join("a.vpk"), &[("a", vec![1])])]);
    let mut left: Vec<_> = others.iter().map(|n| n.to_string()).chain(["pak01_dir.vpk".into()]).collect();
    left.sort();
    assert_eq!(files_in(&on), left, "only old copies of ours go");
}

#[test]
fn a_mod_added_while_the_game_runs_is_not_in_it() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let game = Game::started(10);
    let said = add_only(&f, &[&split(&downloads(&f), "hat_dir.vpk")]);
    assert_eq!(said["added"][0]["note"], "Deadlock is running: it will see this after you restart it.");
    remove(&f, "pak01_dir.vpk").ok();
    drop(game);
    std::fs::write(f.citadel().join("gameinfo.gi"), "\"GameInfo\" { FileSystem { SearchPaths { Game citadel } } }").unwrap();
    let said = add_only(&f, &[&downloads(&f).join("hat_dir.vpk")]);
    assert_eq!(said["added"][0]["note"], "The game's gameinfo.gi does not load citadel/addons, so the game will not see it.");
}

/// Only the copy the app made of a dropped file is deleted, also when adding is stopped.
#[test]
fn a_stopped_job_adds_nothing_and_leaves_nothing() {
    let _alone = held(&seams::ALONE);
    let f = Files::new();
    let hat = vpk(&downloads(&f).join("Hat.vpk"), &[("a.txt", vec![1; 3 << 20])]);
    for stop in [true, false] {
        let h = Harness::new();
        let dropped = PathBuf::from(h.call_bytes("voice_stage_file", std::fs::read(&hat).unwrap(), &[("x-ext", "vpk")]).ok().as_str().unwrap());
        assert!(dropped.is_file());
        let (r, events) = job_of(&h, "library_add", json!({ "dir": f.addons(), "files": [dropped, hat] }), stop);
        if stop {
            assert_eq!((error(r).as_str(), ended(&events).2), ("Cancelled.", "cancelled"));
            assert_eq!(files_in(&f.addons()), [""; 0]);
        } else {
            assert_eq!((r.ok()["added"].as_array().unwrap().len(), ended(&events)), (1, (2, 2, "done")));
        }
        assert!(hat.is_file() && !dropped.exists());
    }
}

// ---- Looking into mods

fn looks(dir: &Path, ids: &[&str]) -> Value {
    Harness::new().call("library_looks", json!({ "dir": dir, "ids": ids, "known": ["astro", "haze"] })).ok().clone()
}

#[test]
fn a_mod_is_looked_into_for_its_heroes_and_what_others_have_too() {
    let f = Files::new();
    let on = f.addons();
    std::fs::create_dir_all(on.join("_disabled")).unwrap();
    let put = |name: &str, files: &[(&str, u8)]| vpk(&on.join(name), &files.iter().map(|(p, b)| (*p, vec![*b; 9])).collect::<Vec<_>>());
    put("pak10_dir.vpk", &[("models/heroes_staging/astro/astro.vmdl_c", 1), ("a/b.vtex_c", 1), ("a/c.vtex_c", 1), ("readme", 1)]);
    put("pak02_dir.vpk", &[("a/b.vtex_c", 2), ("a/c.vtex_c", 1)]);
    put("pak11_dir.vpk", &[("a/b.vtex_c", 2), ("a/c.vtex_c", 3), ("readme", 4)]);
    put("_disabled/pak03_dir.vpk", &[("a/b.vtex_c", 3)]);
    std::fs::write(on.join("pak08_dir.vpk"), "no mod").unwrap();
    let got = looks(&on, &["pak10_dir.vpk", "pak11_dir.vpk", "_disabled/pak03_dir.vpk", "pak02_dir.vpk", "pak08_dir.vpk", "pak09_dir.vpk"]);
    let one = json!({
        "id": "pak10_dir.vpk", "heroes": ["astro"], "files": 4, "kinds": { "": 1, "vmdl_c": 1, "vtex_c": 2 },
        "clashes": [{ "id": "pak02_dir.vpk", "files": 1 }, { "id": "pak11_dir.vpk", "files": 3 }], "cut": false, "gone": []
    });
    assert_eq!(got[0], one, "the one the game takes first is first, and a file that is the same in both is no clash");
    assert_eq!(got[3]["clashes"], json!([{ "id": "pak10_dir.vpk", "files": 1 }, { "id": "pak11_dir.vpk", "files": 1 }]));
    assert_eq!((&got[2]["clashes"], got.as_array().unwrap().len()), (&json!([]), 4), "one that is off clashes with none, one that does not open is left out");
}

#[test]
fn files_without_checksums_clash_by_their_bytes() {
    let f = Files::new();
    let on = f.addons();
    // The letters of one name are not as in the other.
    let put = |name: &str, b: u8| a_mod_of(&on, name, &[(if b == 1 { "a" } else { "A" }, vec![b; 90], 0), ("b", vec![5; 90], 0)], false);
    put("pak01_dir.vpk", 1);
    put("pak02_dir.vpk", 2);
    let clash = |id: &str| looks(&on, &["pak01_dir.vpk", "pak02_dir.vpk"]).as_array().unwrap().iter().find(|l| l["id"] == id).unwrap()["clashes"].clone();
    assert_eq!(clash("pak01_dir.vpk"), json!([{ "id": "pak02_dir.vpk", "files": 1 }]));
    // What can't be read is not told as a clash.
    std::fs::remove_file(on.join("pak02_000.vpk")).unwrap();
    assert_eq!(clash("pak01_dir.vpk"), json!([]));
}

#[test]
fn a_mod_that_is_not_whole_says_so() {
    let f = Files::new();
    let on = f.addons();
    let pak = vpk(&on.join("pak01_dir.vpk"), &[("a", vec![1; 90])]);
    let whole = std::fs::read(&pak).unwrap();
    std::fs::write(&pak, &whole[..whole.len() - 1]).unwrap();
    a_mod_of(&on, "pak02_dir.vpk", &[("a", vec![1; 90], 0), ("b", vec![2; 90], 1), ("c", vec![3; 90], 1)], true);
    std::fs::remove_file(on.join("pak02_000.vpk")).unwrap();
    std::fs::write(on.join("pak02_001.vpk"), [2; 100]).unwrap();
    let got = looks(&on, &["pak01_dir.vpk", "pak02_dir.vpk"]);
    assert_eq!((&got[0]["cut"], &got[0]["gone"]), (&json!(true), &json!([])));
    assert_eq!((&got[1]["cut"], &got[1]["gone"]), (&json!(false), &json!(["pak02_000.vpk", "pak02_001.vpk"])));
}

/// The page asks for a mod by any folder and name, to call it something.
#[test]
fn a_mod_outside_addons_is_looked_into_too() {
    let f = Files::new();
    let dl = downloads(&f);
    vpk(&dl.join("Cool hat.vpk"), &[("models/heroes_staging/haze/haze.vmdl_c", vec![1])]);
    vpk(&dl.join("coat.vpk"), &[("models/heroes_staging/haze/haze.vmdl_c", vec![2])]);
    let got = looks(&dl, &["Cool hat.vpk", "coat.vpk", "../game/citadel/pak01_dir.vpk", "none.vpk"]);
    assert_eq!(got.as_array().unwrap().len(), 2);
    assert_eq!((&got[0]["heroes"], &got[0]["clashes"], &got[0]["cut"]), (&json!(["haze"]), &json!([]), &json!(false)));
}
