//! Scenario 27 (a mod inside a zip), 32 (a mod in numbered parts) and 33 (packs the others leave out).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::inputs::{read, sorted, HUD_IMAGE, OTHER_PARTICLE, PARTICLES, PICKED_PARTICLE, SWAP_SOURCE};
use super::s_edits::shift;
use super::s_install::pin_times;
use super::scenarios::{open, open_at, save_then_pack, Ctx};

const MUTED: &str = "sounds/vo/haze/emote/haze_effort_dash_01.vsnd_c";

/// A small mod: each file of the game with the bytes of the next one of its kind, so none is the game's own.
pub fn small(c: &Ctx) -> Vec<(String, Vec<u8>)> {
    let game = s2_vpk::VpkArchive::open(&c.inp.game).unwrap();
    let mut files = Vec::new();
    for (prefix, suffix, n) in [(PARTICLES, ".vpcf_c", 3), ("panorama/images/hud/", ".vtex_c", 2), ("sounds/vo/haze/", ".vsnd_c", 2)] {
        let paths: Vec<String> = sorted(&game, prefix, suffix).into_iter().take(n).collect();
        files.extend(paths.iter().enumerate().map(|(i, p)| (p.clone(), read(&game, &paths[(i + 1) % n]))));
    }
    files
}

pub fn s27_mod_in_a_zip(c: &Ctx) {
    let mut s = c.scenario("27_mod_in_a_zip");
    let zip = c.sb.out().join("my_mod.zip");
    let small_vpk = c.sb.inputs().join("small_dir.vpk");
    s2_vpk::write_vpk(&small_vpk, &small(c)).unwrap();
    open_at(c, &mut s, &small_vpk);
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    s.call("edits_save", json!({}));
    s.call("export_dmm", json!({ "output": zip, "pakName": "pak42_dir.vpk", "omitBundledMedia": false }));
    open_at(c, &mut s, &zip);
    s.call("edit_state", json!({}));
    s.edit("vfx_apply", json!({ "paths": [OTHER_PARTICLE], "recolor": shift() }));
    s.edit("voice_mute_clips", json!({ "clips": [MUTED], "mute": true }));
    save_then_pack(c, &mut s, "full_dir.vpk", false, false);
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    // The zip again: the same copy, and its save.
    open_at(c, &mut s, &zip);
    s.call("edit_state", json!({}));
    s.call("edits_load", json!({}));
    s.call("edited_paths", json!({}));
    s.call("export_dmm", json!({ "output": c.sb.out().join("again.zip"), "pakName": null, "omitBundledMedia": false }));
    // Lets go of the copy, which the sandbox empties next.
    open(c, &mut s);
    c.done(s);
}

/// Writes `files` as `<stem>_dir.vpk` with two numbered parts. Every third file is in the index itself, and the first of
/// each kind has its first bytes there.
pub fn in_parts(dir: &Path, stem: &str, files: &[(String, Vec<u8>)]) -> PathBuf {
    const INDEX: usize = 2;
    std::fs::create_dir_all(dir).unwrap();
    let mut kinds = BTreeMap::<&str, BTreeMap<&str, BTreeMap<&str, &[u8]>>>::new();
    for (path, bytes) in files {
        let ((folder, file), bytes) = (path.rsplit_once('/').unwrap(), bytes.as_slice());
        let (name, kind) = file.rsplit_once('.').unwrap();
        kinds.entry(kind).or_default().entry(folder).or_default().insert(name, bytes);
    }
    let (mut tree, mut parts, mut n) = (Vec::new(), [const { Vec::new() }; 3], 0);
    let text = |tree: &mut Vec<u8>, s: &str| tree.extend([s.as_bytes(), &[0]].concat());
    for (kind, folders) in kinds {
        text(&mut tree, kind);
        let mut first = 16;
        for (folder, names) in folders {
            text(&mut tree, folder);
            for (name, bytes) in names {
                text(&mut tree, name);
                let (part, (head, rest)) = (n % 3, bytes.split_at(first));
                tree.extend(crc32fast::hash(bytes).to_le_bytes());
                tree.extend((head.len() as u16).to_le_bytes());
                tree.extend(if part == INDEX { 0x7fff } else { part as u16 }.to_le_bytes());
                tree.extend((parts[part].len() as u32).to_le_bytes());
                tree.extend((rest.len() as u32).to_le_bytes());
                tree.extend([0xff, 0xff]);
                tree.extend(head);
                parts[part].extend(rest);
                (n, first) = (n + 1, 0);
            }
            tree.push(0);
        }
        tree.push(0);
    }
    tree.push(0);
    let head = [0x55aa_1234u32, 1, tree.len() as u32].map(u32::to_le_bytes).concat();
    for (i, part) in parts[..INDEX].iter().enumerate() {
        std::fs::write(dir.join(format!("{stem}_{i:03}.vpk")), part).unwrap();
    }
    let index = dir.join(format!("{stem}_dir.vpk"));
    std::fs::write(&index, [head, tree, parts[INDEX].clone()].concat()).unwrap();
    index
}

pub fn s32_numbered_parts(c: &Ctx) {
    let mut s = c.scenario("32_numbered_parts");
    let files = small(c);
    in_parts(&c.sb.addons(), "pak05", &files);
    pin_times(&c.sb.addons());
    let lib = s.call("library_scan", json!({ "gameVpk": c.sb.root.join("pak01_dir.vpk") }));
    let of = |more: Value| {
        let mut args = json!({ "dir": lib.ok()["dir"], "id": "pak05_dir.vpk" });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    s.call("library_vpk", of(json!({ "output": c.sb.out().join("library_dir.vpk") })));
    s.call("library_extract", of(json!({ "outDir": c.sb.out(), "name": "In parts" })));
    let zip = c.sb.out().join("library.zip");
    s.call("library_export", of(json!({ "output": zip })));
    // Such a mod changed and packed: the packer writes one file.
    open_at(c, &mut s, &in_parts(&c.sb.inputs().join("parts"), "pak06", &files));
    s.edit("vfx_apply", json!({ "paths": [PICKED_PARTICLE], "recolor": shift() }));
    save_then_pack(c, &mut s, "full_dir.vpk", false, false);
    save_then_pack(c, &mut s, "without_media_dir.vpk", false, true);
    s.call("export_dmm", json!({ "output": c.sb.out().join("my_mod.zip"), "pakName": "pak06_dir.vpk", "omitBundledMedia": false }));
    // The zip with the parts in it.
    open_at(c, &mut s, &zip);
    save_then_pack(c, &mut s, "from_zip_dir.vpk", false, false);
    open(c, &mut s);
    c.done(s);
}

pub fn s33_other_packs(c: &Ctx) {
    let mut s = c.scenario("33_other_packs");
    // Two models that share files, then one that is not there after one that is.
    s.call("extractor_open", json!({ "path": c.inp.game }));
    let models = |paths: [&str; 2], name: &str| json!({ "paths": paths, "output": c.sb.out().join(name) });
    s.call("extractor_vpk", models(FEATHERS, "two_models_dir.vpk"));
    s.call("extractor_vpk", models([SWAP_SOURCE, "models/not/there.vmdl_c"], "missing_dir.vpk"));
    // Capital letters, as other tools write them: a path of the game's, and one path in two spellings.
    let mut files = small(c);
    let twice = files[1].1.clone();
    files[0].0 = files[0].0.to_uppercase().replace(".VPCF_C", ".vpcf_c");
    files.push((files[2].0.replace("particles/", "Particles/"), twice));
    open_at(c, &mut s, &in_parts(&c.sb.inputs().join("parts"), "pak07", &files));
    s.call("pack_vpk", json!({ "output": c.sb.out().join("capitals_dir.vpk"), "onlyEdits": false }));
    s.call("extract_vpk", json!({ "paths": [SWAP_SOURCE], "folders": ["", "sounds/vo/haze"], "game": false, "output": c.sb.out().join("extracted.vpk") }));
    // An older pack of that name is replaced; a refused pack leaves it.
    let old = c.sb.out().join("old_dir.vpk");
    std::fs::write(&old, b"old").unwrap();
    s.call("pack_vpk", json!({ "output": old, "onlyEdits": true }));
    let kept = std::fs::read(&old).unwrap();
    assert_eq!(kept, b"old", "a refused pack changed the file");
    s.edit("texture_image", json!({ "path": HUD_IMAGE, "pngPath": c.inp.png }));
    save_then_pack(c, &mut s, "old_dir.vpk", false, true);
    c.done(s);
}

/// Two models with one material.
const FEATHERS: [&str; 2] = ["models/heroes_wip/baba/pigeon_effect_feather_a.vmdl_c", "models/heroes_wip/baba/pigeon_effect_feather_b.vmdl_c"];
