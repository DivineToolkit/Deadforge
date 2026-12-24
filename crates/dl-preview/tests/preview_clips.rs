//! Every clip of some heroes plays, or says that it moves nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test")]

use dl_preview::{ClipKind, FileResolver, ModelSession};

mod game;
use game::Game;

#[test]
#[ignore = "reads the installed game"]
fn every_clip_of_ten_heroes_plays() {
    let Some(src) = Game::open() else { return };
    let heroes = [
        "heroes_staging/haze/haze",
        "heroes_wip/abrams/abrams",
        "heroes_staging/shiv/shiv",
        "heroes_staging/digger/digger",
        "heroes_staging/bebop/bebop",
        "heroes_staging/ghost/ghost",
        "heroes_wip/nurse/nurse",
        "heroes_wip/priest/priest",
        "heroes_wip/punkgoat/punkgoat",
        "heroes_wip/ratking/ratking",
    ];
    let one = &|hero: &str| {
        let path = format!("models/{hero}.vmdl_c");
        let s = ModelSession::open(&src.resolve(&path).unwrap(), &path, &src).unwrap();
        let (mut stored, mut loose, mut nothing) = (0, 0, 0);
        for c in s.clips() {
            match s.clip_glb(c.index, &src) {
                Ok(g) => {
                    let file = gltf::Gltf::from_slice(&g.glb).unwrap_or_else(|e| panic!("{path} {}: {e}", c.name));
                    assert_eq!(file.document.animations().count(), 1);
                    *if c.kind == ClipKind::Loose { &mut loose } else { &mut stored } += 1;
                }
                Err(e) => {
                    assert!(e.to_string().contains("animates none of this model's bones"), "{path} {}: {e}", c.name);
                    nothing += 1;
                }
            }
        }
        println!("{hero}: {stored} stored, {loose} loose, {nothing} of other bones");
        (stored, loose)
    };
    let all: Vec<(usize, usize)> = std::thread::scope(|t| heroes.map(|h| t.spawn(move || one(h))).into_iter().map(|j| j.join().unwrap()).collect());
    assert!(all.iter().all(|(stored, loose)| stored + loose > 50), "{all:?}");
}

/// Heroes whose guns rest at the origin hold them once they stand in the hero select clip.
#[test]
#[ignore = "reads the installed game"]
fn every_hero_opens_in_its_hero_select_clip() {
    let Some(src) = Game::open() else { return };
    let (mut opened, mut without) = (Vec::new(), Vec::new());
    let models: Vec<String> = src.0.entries().iter().map(|e| e.path().to_string()).filter(|p| p.starts_with("models/hero") && p.ends_with(".vmdl_c")).collect();
    for path in models {
        let bytes = src.resolve(&path).unwrap();
        let graphs = s2_model::Model::parse(&bytes).ok().and_then(|m| m.anim_graphs().ok()).unwrap_or_default();
        if !graphs.iter().any(|g| g.graph.contains("hero_ui")) {
            continue;
        }
        let mut s = ModelSession::open(&bytes, &path, &src).unwrap();
        s.add_clips(&s.opening().map(|o| o.file).into_iter().collect::<Vec<_>>());
        let Some(o) = s.opening() else {
            without.push(path);
            continue;
        };
        let clip = s.clip_glb(o.index.unwrap_or_else(|| panic!("{path}: no {}", o.file)), &src).unwrap_or_else(|e| panic!("{path}: {e}"));
        println!("{path}: {} {:.2} s, looping {}, additive {:?}", o.file, clip.info.duration.unwrap(), o.looping, clip.info.additive);
        assert_eq!(clip.info.additive, Some(false), "{path}");
        opened.push(path);
    }
    println!("{} open, none for {without:?}", opened.len());
    // The rest are what heroes summon and turn into: they never stand in the hero select.
    assert!(opened.len() >= 50 && without.len() <= 5, "{} open, not {without:?}", opened.len());
}
