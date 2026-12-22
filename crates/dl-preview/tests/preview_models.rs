//! Every model of the game becomes a file that viewers read.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use dl_preview::{FileResolver, ModelSession, ResourceSource};
use serde_json::Value;

mod game;
use game::{accessor, chunks, Game};

/// The game without its textures: pictures are the pins' work.
struct Bare(Game);
impl FileResolver for Bare {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        (!path.ends_with(".vtex_c")).then(|| self.0.resolve(path)).flatten()
    }
}
impl ResourceSource for Bare {
    fn list_files(&self, _: &str, _: &str) -> Vec<String> {
        vec![]
    }
    fn contains(&self, path: &str) -> bool {
        self.0.contains(path)
    }
}

/// What is wrong with a file, and how many skins it has.
fn faults(glb: &[u8]) -> Result<usize, String> {
    let (j, bin) = chunks(glb);
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    if !list(&j["nodes"]).is_empty() {
        gltf::Gltf::from_slice(glb).map_err(|e| e.to_string())?;
    }
    for m in list(&j["meshes"]) {
        for p in list(&m["primitives"]) {
            let a = &p["attributes"];
            let n = accessor(&j, bin, &a["POSITION"]).len();
            for (name, x) in a.as_object().unwrap() {
                let rows = accessor(&j, bin, x);
                if rows.len() != n || rows.iter().flatten().any(|v| !v.is_finite()) {
                    return Err(format!("{name} is not {n} numbers"));
                }
                if name == "WEIGHTS_0" && rows.iter().any(|w| (w.iter().sum::<f64>() - 1.0).abs() > 1e-3) {
                    return Err("weights that do not sum to 1".into());
                }
            }
            if accessor(&j, bin, &p["indices"]).iter().any(|i| i[0] >= n as f64) {
                return Err("a triangle past the vertices".into());
            }
        }
    }
    Ok(list(&j["skins"]).len())
}

#[test]
#[ignore = "reads the installed game"]
fn every_game_model_becomes_a_valid_file() {
    let Some(game) = Game::open() else { return };
    let src = Bare(game);
    let models: Vec<&str> = src.0 .0.entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vmdl_c")).collect();
    let (next, wrong, skins) = (AtomicUsize::new(0), Mutex::new(Vec::new()), Mutex::new([0; 4]));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(&path) = models.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let Some(bytes) = src.resolve(path) else { continue };
                    let made = ModelSession::open(&bytes, path, &src).and_then(|m| m.glb(&src, 64)).map_err(|e| e.to_string());
                    match made.and_then(|glb| faults(&glb)) {
                        Ok(n) => skins.lock().unwrap()[n.min(3)] += 1,
                        Err(e) => wrong.lock().unwrap().push(format!("{path}: {e}")),
                    }
                }
            });
        }
    });
    let (wrong, skins) = (wrong.into_inner().unwrap(), skins.into_inner().unwrap());
    println!("{} models; without a skin, one, two, more: {skins:?}", models.len());
    assert!(wrong.is_empty(), "{} models:\n{}", wrong.len(), wrong.join("\n"));
}
