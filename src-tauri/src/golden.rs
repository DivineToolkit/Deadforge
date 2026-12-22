//! Golden outputs: every workflow that writes game files, run on fixed inputs from the installed game.
//! `DEADFORGE_GOLDEN_DIR=<dir> DEADFORGE_GOLDEN_LABEL=<label> cargo test -p deadlock-tool golden -- --ignored`
//! The label is required and names a new folder; an existing recording is never overwritten.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use s2_vpk::{Layers, VpkArchive};

use super::*;

const PARTICLES: &str = "particles/abilities/abrams/";
const MATERIAL: &str = "models/heroes_staging/hornet_v3/materials/vindicta_headv2.vmat_c";
const ALPHA_TEST_MATERIAL: &str = "models/heroes_wip/artist/materials/artist_hair_cards.vmat_c";
// Its colour texture is shared with `hazev2_head_invis`.
const SHARED_COLOR_MATERIAL: &str = "models/heroes_staging/haze/materials/hazev2_head.vmat_c";
const SWAP_TARGET: &str = "models/heroes_staging/haze/haze.vmdl_c";
const SWAP_SOURCE: &str = "models/abilities/ice_dome.vmdl_c";
const GRAPH: &str = "animgraphs/animgraph2/hero/hero_melee.vnmgraph+abrams.vnmgraph_c";
const PHYS_MODEL: &str = "models/heroes_staging/haze/haze.vmdl_c";
const TITLES: [&str; 2] = ["panorama/images/heroes/hero_names/abrams.vsvg_c", "panorama/images/heroes/hero_names/abrams_localized.vsvg_c"];
const PANORAMA_IMAGE: &str = "panorama/images/seasonal/2025/hideout_label_backer_psd.vtex_c";
const TITLE_SVG: &str =
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="50" viewBox="0 0 200 50"><path d="M0 0 L200 0 L200 50 Z" fill="#ffffff"/></svg>"##;

// Writes `<run>/<workflow>/<game path>` and keeps every output for the pack.
struct Run {
    root: PathBuf,
    edits: BTreeMap<String, Vec<u8>>,
    notes: Vec<String>,
    counts: BTreeMap<String, usize>,
}

impl Run {
    fn put(&mut self, workflow: &str, path: &str, bytes: Vec<u8>) {
        let file = self.root.join(workflow).join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, &bytes).unwrap();
        *self.counts.entry(workflow.to_string()).or_default() += 1;
        self.edits.insert(path.to_string(), bytes);
    }

    // Records an output without adding it to the pack.
    fn put_aside(&mut self, workflow: &str, path: &str, bytes: Vec<u8>) {
        let before = self.edits.get(path).cloned();
        self.put(workflow, path, bytes);
        match before {
            Some(b) => self.edits.insert(path.to_string(), b),
            None => self.edits.remove(path),
        };
    }

    fn note(&mut self, line: String) {
        println!("{line}");
        self.notes.push(line);
    }
}

fn read(v: &VpkArchive, path: &str) -> Vec<u8> {
    v.read(v.get(path).unwrap_or_else(|| panic!("{path}: not in the game"))).unwrap()
}

fn sorted(v: &VpkArchive, prefix: &str, suffix: &str) -> Vec<String> {
    let mut out: Vec<String> = v.entries().iter().map(|e| e.path().to_owned()).filter(|p| p.starts_with(prefix) && p.ends_with(suffix)).collect();
    out.sort_unstable();
    out
}

fn compiled(p: &str) -> String {
    format!("{}_c", p.trim_end_matches("_c"))
}

fn particles(game: &VpkArchive, run: &mut Run) {
    let stops = [
        dl_vfx::heat::Stop { pos: 0.0, rgb: [255, 255, 255] },
        dl_vfx::heat::Stop { pos: 0.5, rgb: [255, 128, 0] },
        dl_vfx::heat::Stop { pos: 1.0, rgb: [128, 0, 0] },
    ];
    // The same argument shapes the page sends to `vfx_apply`.
    let recolors: Vec<(&str, RecolorArg)> = [
        ("recolor_shift", serde_json::json!({ "mode": "shift", "t": { "hue": 120.0, "sat": 1.2, "val": 0.9 } })),
        ("recolor_pick", serde_json::json!({ "mode": "pick", "color": [40, 160, 255], "keepBrightness": true })),
        ("recolor_palette", serde_json::json!({ "mode": "palette", "colors": [[255, 240, 200], [255, 120, 0], [120, 0, 0]], "by": "warm", "lo": 0.0, "hi": 1.0, "keepBrightness": false })),
    ]
    .into_iter()
    .map(|(w, v)| (w, serde_json::from_value(v).expect("recolor argument")))
    .collect();
    for p in sorted(game, PARTICLES, ".vpcf_c").into_iter().take(8) {
        let b = read(game, &p);
        run.note(format!("particle {p}"));
        for (i, (workflow, arg)) in recolors.iter().enumerate() {
            match dl_vfx::recolor_vpcf(&b, |c| arg.apply(c)) {
                Ok(x) if x.changed > 0 && i == 0 => run.put(workflow, &p, x.bytes),
                Ok(x) if x.changed > 0 => run.put_aside(workflow, &p, x.bytes),
                Ok(_) => run.note(format!("  {workflow}: no colors")),
                Err(e) => run.note(format!("  {workflow}: {e}")),
            }
        }
        match dl_vfx::heat::heat_vpcf(&b, &stops) {
            Ok((bytes, _)) => run.put("heat", &p, bytes),
            Err(e) => run.note(format!("  heat: {e}")),
        }
        match dl_vfx::hide_vpcf(&b) {
            Ok(x) if x.changed > 0 => run.put("hide", &p, x.bytes),
            Ok(_) => run.note("  hide: nothing to hide".into()),
            Err(e) => run.note(format!("  hide: {e}")),
        }
    }
}

// A fixed 256x256 picture with a gradient alpha.
fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(256, 256, |x, y| image::Rgba([x as u8, y as u8, 128, (x ^ y) as u8]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

// The alpha patch of `material` as `texture_alpha` makes it: the material and the textures its plan asks for.
fn alpha_patch(layers: &Layers, material: &str, workflow: &str, run: &mut Run) -> (Vec<u8>, dl_preview::MaterialPatch) {
    let m = layers.read(material).unwrap();
    let materials = || layers.entries().map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".vmat_c")).collect::<Vec<_>>();
    let users = |t: &str| dl_preview::texture_users(materials().into_iter().filter_map(|p| layers.read(&p).ok().map(|b| (p, b))), t);
    let read = |p: &str| layers.read(p).map_err(|e| e.to_string());
    let mp = dl_preview::patch_material_alpha(&m, material, &read, &png(), &users, &|p| !layers.contains(p)).unwrap();
    run.note(format!("{workflow}: {material} {:?}, colour {}, metalness {:?}", mp.mode, mp.color_path, mp.metalness.as_ref().map(|x| &x.0)));
    if let Some(op) = material_texture(&m, "g_tNprOutlineMask").filter(|p| !p.starts_with("materials/default/")) {
        run.put(workflow, &op, dl_preview::outline_mask(&layers.read(&op).unwrap(), &mp.color.alpha).unwrap());
    }
    run.put(workflow, &mp.color_path, mp.color.vtex_c.clone());
    if let Some((p, Some(b))) = &mp.metalness {
        run.put(workflow, p, b.clone());
    }
    if let Some(b) = &mp.material {
        run.put(workflow, material, b.clone());
    }
    (m, mp)
}

fn textures(layers: &Layers, run: &mut Run) {
    let png = png();
    let (m, mp) = alpha_patch(layers, MATERIAL, "texture_alpha", run);
    alpha_patch(layers, ALPHA_TEST_MATERIAL, "texture_alpha_tested", run);
    alpha_patch(layers, SHARED_COLOR_MATERIAL, "texture_alpha_shared", run);
    let mut all = material_picture_textures(&m);
    let main = all.remove(0);
    let filters = dl_preview::color_mip_filters(&m, &main);
    run.put("texture_image", &main, dl_preview::replace_image_filtered(&layers.read(&main).unwrap(), &png, true, filters).unwrap().vtex_c);
    for t in all {
        run.put("texture_image", &t, dl_preview::replace_image(&layers.read(&t).unwrap(), &png).unwrap().vtex_c);
    }
    // `texture_image` reads the material and its colour texture through the edit-aware read, so the image lands on the alpha patch.
    let patched_m = mp.material.clone().unwrap_or(m);
    let main = material_picture_textures(&patched_m).remove(0);
    let filters = dl_preview::color_mip_filters(&patched_m, &main);
    let patched = if main == mp.color_path { mp.color.vtex_c.clone() } else { layers.read(&main).unwrap() };
    run.put_aside("texture_stacked", &main, dl_preview::replace_image_filtered(&patched, &png, true, filters).unwrap().vtex_c);
    run.put_aside("texture_noshape", &main, dl_preview::replace_image_filtered(&patched, &png, false, filters).unwrap().vtex_c);
}

// A UI image replaced by its own path, as the hero and HUD image pages do.
fn ui_image(game: &VpkArchive, layers: &Layers, run: &mut Run) {
    let png = png();
    for path in sorted(game, "panorama/images/hud/", ".vtex_c") {
        let Ok(x) = dl_preview::replace_image_shaped(&layers.read(&path).unwrap(), &png, true) else { continue };
        run.note(format!("ui image {path}"));
        run.put("texture_direct", &path, x.vtex_c);
        return;
    }
    panic!("no UI image could be replaced");
}

fn model_swap(game: &VpkArchive, layers: &Layers, run: &mut Run) {
    let mut g = dl_vfx::model_swap::gather(SWAP_SOURCE, SWAP_TARGET, |p| game.get(p).and_then(|e| game.read(e).ok())).unwrap();
    g.files.retain(|p, _| !(p.starts_with("materials/default/") && layers.contains(p)));
    for (p, b) in g.files {
        run.put("model_swap", &p, b);
    }
}

fn voice(game: &VpkArchive, layers: &Layers, run: &mut Run) {
    let clips = sorted(game, "sounds/vo/", ".vsnd_c");
    let audio = dl_voice::prepare(&dl_voice::clip_mp3(&read(game, &clips[3])).unwrap()).unwrap();
    let mut e = Edits::default();
    for c in &clips[..3] {
        let b = dl_voice::mint_clip(&read(game, c), &audio).unwrap().0;
        e.voice_edits.insert(c.clone(), Blob::from(b.clone()));
        run.put("voice_replace", c, b);
    }
    let silent = dl_voice::mint_silent(&read(game, &clips[4])).unwrap();
    e.voice_edits.insert(clips[4].clone(), Blob::from(silent.clone()));
    run.put("voice_mute", &clips[4], silent);
    // The event files that play them, as a voice edit in the app rebuilds them.
    let edited = e.voice_edits.keys().cloned().collect();
    sync_voice_events(&mut e, layers, &dl_voice::EventsMap::build(layers), &edited).unwrap();
    for (p, b) in e.voice_events.iter() {
        run.put("voice_events", p, b.to_vec());
    }
}

fn animation(layers: &Layers, run: &mut Run) {
    let g = layers.read(GRAPH).unwrap();
    let info = dl_vfx::anim::graph_info(&g).unwrap();
    // The first two clip slots some node plays.
    let clips: Vec<_> = info.slots.iter().filter(|s| s.clip.ends_with(".vnmclip") && !s.used_by.is_empty()).collect();
    let (a, b) = (clips[0], clips[1]);
    run.note(format!("anim: slots {} {} and {} {}", a.index, a.clip, b.index, b.clip));
    let swapped = dl_vfx::anim::swap_clips(&g, &[(a.clip.clone(), b.clip.clone())]).unwrap();
    run.put("anim_swap", GRAPH, swapped.clone());
    run.put("anim_loop", GRAPH, dl_vfx::anim::set_slot_looping(&swapped, a.index, !a.looping).unwrap());
    let (skel, rest) = neck_data(layers, &info.skeleton).expect("skeleton and model");
    let src = layers.read(&compiled(&b.clip)).unwrap();
    let reference = layers.read(&compiled(&a.clip)).unwrap();
    run.put("anim_soften", &compiled(&b.clip), dl_vfx::anim::soften_neck(&src, &skel, &rest, 0.35).unwrap());
    let model = info.skeleton.strip_suffix(".vnmskel").map(|m| format!("{m}.vmdl_c")).unwrap();
    let vm = layers.read(&model).unwrap();
    run.put("anim_place", &compiled(&placed_copy_name(&a.clip, &b.clip)), dl_vfx::anim::place_clip(&src, &reference, &skel, &vm).unwrap());
    match dl_vfx::anim::embedded_names(&vm).first() {
        Some((name, _)) => {
            let dir = info.skeleton.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let clip = dl_vfx::anim::clip_from_embedded(&reference, &skel, &vm, name).unwrap();
            run.put("anim_embedded", &format!("{dir}/clips/{name}.vnmclip_c"), clip);
        }
        None => run.note(format!("anim_embedded: {model} has no embedded animations")),
    }
}

fn physics(game: &VpkArchive, run: &mut Run) {
    let b = read(game, PHYS_MODEL);
    let donors = physics::donor_models(game);
    let mut tuned = physics::PhysSettings::default();
    for id in physics::group_ids(&b).unwrap() {
        tuned.groups.insert(id, physics::GroupSetting { on: true, stiffness: 0.5, gravity: 2.0, radius: 1.5, weight: 1.0, friction: 1.0 });
    }
    // The first free bone pair under a moving parent, as in the phys_add chain test.
    let offer = serde_json::to_value(phys_add::offer(&b).unwrap()).unwrap();
    let bones = offer["bones"].as_array().unwrap();
    let free = |x: &serde_json::Value| !x["body"].as_bool().unwrap() && x["cloth"].is_null();
    let tip = bones
        .iter()
        .find(|x| {
            let p = x["parent"].as_i64().unwrap();
            p >= 0 && free(x) && free(&bones[p as usize]) && bones[p as usize]["pos"] != x["pos"]
        })
        .unwrap();
    let chain = serde_json::json!({ "bones": [bones[tip["parent"].as_i64().unwrap() as usize]["name"], tip["name"]] });
    let added = physics::PhysSettings { added: vec![serde_json::from_value(chain).unwrap()], ..Default::default() };
    let loose = physics::PhysSettings { loose: 0.5, ..Default::default() };
    for (workflow, settings) in [("physics_tune", tuned), ("physics_add", added), ("physics_loose", loose)] {
        match physics::tune(b.clone(), &settings, &donors) {
            Ok(Some((bytes, _))) => run.put(workflow, PHYS_MODEL, bytes),
            Ok(None) => run.note(format!("{workflow}: no edit")),
            Err(e) => run.note(format!("{workflow}: {e}")),
        }
    }
}

fn hero_select(layers: &Layers, run: &mut Run) {
    let svg = select::plain_svg(TITLE_SVG).unwrap();
    for t in TITLES {
        run.put("hero_title", t, select::title_file(&layers.read(t).unwrap(), &svg).unwrap());
    }
    for path in select::name_files(layers) {
        let Some(base) = select::name_bytes(layers, &path) else { continue };
        match select::renamed(&path, &base, &base, "hornet", Some("Golden")) {
            Ok(new) if new != base => run.put("hero_name", &path, new),
            Ok(_) => {}
            Err(e) => run.note(format!("hero_name: {e}")),
        }
    }
}

fn pack(game_path: &Path, layers: &Layers, run: &mut Run) {
    let file = run.root.join("pack").join("pak01_dir.vpk");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mod_layer = mod_layer_files(layers, &run.edits);
    let (files, edited, _) = write_pack(&file, layers, std::mem::take(&mut run.edits), true, false).unwrap();
    run.note(format!("pack: {files} files, {edited} edited"));
    pack_full(game_path, mod_layer, run);
}

// Recorded outputs plus a few unmodified game files, as a mod someone made on top of the game.
fn mod_layer_files(layers: &Layers, edits: &BTreeMap<String, Vec<u8>>) -> Vec<(String, Vec<u8>)> {
    let game = layers.top();
    let mut files: BTreeMap<String, Vec<u8>> = edits.clone();
    for (prefix, suffix) in [(PARTICLES, ".vpcf_c"), ("panorama/images/", ".vtex_c"), ("sounds/vo/", ".vsnd_c")] {
        for p in sorted(game, prefix, suffix).into_iter().rev().take(3) {
            files.entry(p.clone()).or_insert_with(|| read(game, &p));
        }
    }
    files.into_iter().collect()
}

// The pack of a mod layer over the game, with the stock-skip and bundled-media rules on.
fn pack_full(game_path: &Path, files: Vec<(String, Vec<u8>)>, run: &mut Run) {
    let tmp = std::env::temp_dir().join(format!("deadforge-golden-mod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mod_vpk = tmp.join("pak99_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &files).unwrap();
    let layers = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), Some(VpkArchive::open(game_path).unwrap()));
    let file = run.root.join("pack_full").join("pak01_dir.vpk");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let result = write_pack(&file, &layers, BTreeMap::new(), false, true);
    drop(layers);
    let _ = std::fs::remove_dir_all(&tmp);
    let (kept, _, _) = result.unwrap();
    run.note(format!("pack_full: {} files given, {kept} kept", files.len()));
}

// A mod holding a Panorama image at twice its size, packed over the game: the image gets a fill size of its new size.
fn pack_panorama(game_path: &Path, run: &mut Run) {
    let game = VpkArchive::open(game_path).unwrap();
    let stock = read(&game, PANORAMA_IMAGE);
    let t = s2_texture::Texture::parse(&stock).unwrap();
    let (w, h) = (u32::from(t.header().width) * 2, u32::from(t.header().height) * 2);
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 128, 255]).collect();
    let big = t.resize(&s2_texture::Image::rgba8(w, h, px).unwrap()).unwrap();
    let tmp = std::env::temp_dir().join(format!("deadforge-golden-panorama-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mod_vpk = tmp.join("pak98_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &[(PANORAMA_IMAGE.to_string(), big)]).unwrap();
    let layers = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), Some(game));
    let file = run.root.join("pack_panorama").join("pak01_dir.vpk");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let result = write_pack(&file, &layers, BTreeMap::new(), false, false);
    drop(layers);
    let _ = std::fs::remove_dir_all(&tmp);
    let (files, _, _) = result.unwrap();
    run.note(format!("pack_panorama: {PANORAMA_IMAGE} at {w}x{h}, {files} files"));
}

// The new folder a run is written to: a required label, never an existing recording.
fn run_root(dir: &Path, label: Option<&str>) -> Result<PathBuf, String> {
    let label = label.map(str::trim).filter(|l| !l.is_empty()).ok_or("set DEADFORGE_GOLDEN_LABEL to name this run")?;
    let mut parts = Path::new(label).components();
    let root = match (parts.next(), parts.next()) {
        (Some(std::path::Component::Normal(_)), None) => dir.join(label),
        _ => return Err(format!("label {label:?} must be a single folder name")),
    };
    if root.exists() {
        return Err(format!("{} already exists: remove it or pick another label", root.display()));
    }
    Ok(root)
}

#[test]
fn run_root_is_a_new_named_subfolder() {
    let dir = std::env::temp_dir().join(format!("deadforge-golden-label-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("taken")).unwrap();
    for missing in [None, Some(""), Some("   ")] {
        let e = run_root(&dir, missing).unwrap_err();
        assert!(e.contains("DEADFORGE_GOLDEN_LABEL"), "{e}");
    }
    assert_eq!(run_root(&dir, Some(" check ")).unwrap(), dir.join("check"));
    for bad in [".", "..", "a/b", "a\\b", "/abs", "C:\\x"] {
        assert!(run_root(&dir, Some(bad)).is_err(), "{bad}");
    }
    let e = run_root(&dir, Some("taken")).unwrap_err();
    assert!(e.contains("taken") && e.contains("remove"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "reads the installed game, writes DEADFORGE_GOLDEN_DIR"]
fn record_golden_outputs() {
    let Some(dir) = std::env::var_os("DEADFORGE_GOLDEN_DIR") else {
        eprintln!("skipped: set DEADFORGE_GOLDEN_DIR");
        return;
    };
    let label = std::env::var("DEADFORGE_GOLDEN_LABEL").ok();
    let root = run_root(Path::new(&dir), label.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    let Some(corpus) = s2_testkit::Corpus::open() else { return };
    std::fs::create_dir_all(&root).unwrap();
    let game = VpkArchive::open(corpus.install().game_vpk()).unwrap();
    let layers = Layers::new(VpkArchive::open(corpus.install().game_vpk()).unwrap(), None);
    let mut run = Run { root: root.clone(), edits: BTreeMap::new(), notes: vec![format!("build {:?}", corpus.install().build_id())], counts: BTreeMap::new() };
    particles(&game, &mut run);
    textures(&layers, &mut run);
    ui_image(&game, &layers, &mut run);
    model_swap(&game, &layers, &mut run);
    voice(&game, &layers, &mut run);
    animation(&layers, &mut run);
    physics(&game, &mut run);
    hero_select(&layers, &mut run);
    pack(&corpus.install().game_vpk(), &layers, &mut run);
    pack_panorama(&corpus.install().game_vpk(), &mut run);
    let counts: Vec<String> = run.counts.iter().map(|(w, n)| format!("files {w}: {n}")).collect();
    run.notes.extend(counts);
    std::fs::write(root.join("inputs.txt"), run.notes.join("\n") + "\n").unwrap();
}
