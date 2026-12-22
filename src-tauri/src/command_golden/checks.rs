//! Commands on a small mod, through the real state; run alone, as the recorder.

use std::path::PathBuf;

use s2_resource::{FourCC, Resource};
use s2_vpk::VpkArchive;
use serde_json::json;

use super::harness::{Harness, Reply};
use super::sandbox::Sandbox;

/// The game archive, and the app on a sandbox with a mod of `files` open.
fn with_mod(name: &str, files: impl Fn(&VpkArchive) -> Vec<(String, Vec<u8>)>, run: impl Fn(&Harness)) {
    let corpus = s2_testkit::Corpus::open().expect("the game install was not found");
    let game: PathBuf = corpus.install().game_vpk();
    let sb = Sandbox::new(std::env::temp_dir().join(format!("deadforge-check-{name}-{}", std::process::id())));
    let mod_vpk = sb.inputs().join("pak99_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &files(&VpkArchive::open(&game).unwrap())).unwrap();
    let h = Harness::new();
    h.call("open_vpk", json!({ "path": mod_vpk, "gamePath": game })).ok();
    run(&h);
    drop(h);
    let root = sb.root.clone();
    drop(sb);
    let _ = std::fs::remove_dir_all(root);
}

/// `model` with bytes of one block changed in place.
fn poked(model: &[u8], block: usize, edits: &[(usize, u8)]) -> Vec<u8> {
    let res = Resource::parse(model).unwrap();
    assert_eq!(res.blocks()[block].kind, FourCC::MIDX);
    let mut b = res.block(block).unwrap().to_vec();
    for &(at, x) in edits {
        b[at] = x;
    }
    let mut buf = res.to_buf();
    buf.replace(block, b).unwrap();
    buf.encode()
}

/// Every preview command answers with an error on a damaged model, and the app goes on.
#[test]
#[ignore = "reads the installed game; run alone"]
fn damaged_models_give_an_error_in_the_preview() {
    let good = "models/heroes_staging/haze/haze.vmdl_c";
    let bad = ["models/t/index_a.vmdl_c", "models/t/index_b.vmdl_c", "models/t/data.vmdl_c", "models/t/phys.vmdl_c"];
    let files = |v: &VpkArchive| {
        let haze = super::inputs::read(v, good);
        let damaged = [
            poked(&haze, 8, &[(23347, 158), (18711, 255), (16277, 117)]),
            poked(&haze, 5, &[(22715, 185), (18178, 187), (4838, 13)]),
            crate::phys_add::tests::damaged(&haze, FourCC::DATA, 17),
            crate::phys_add::tests::damaged(&haze, FourCC::PHYS, 21),
        ];
        bad.iter().map(|p| p.to_string()).zip(damaged).chain([(good.to_string(), haze)]).collect()
    };
    with_mod("damaged", files, |h| {
        for path in bad {
            for cmd in ["model_preview_glb", "model_preview", "model_open", "model_thumb_glb", "phys_clips"] {
                let r = h.call(cmd, json!({ "path": path }));
                assert!(matches!(&r, Reply::Err(e) if e.as_str().is_some_and(|e| !e.is_empty())), "{cmd} {path}: no error");
            }
        }
        assert!(matches!(h.call("model_preview_glb", json!({ "path": good })), Reply::Raw(_)));
    });
}
