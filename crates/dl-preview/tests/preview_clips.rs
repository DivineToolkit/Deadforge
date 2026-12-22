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
