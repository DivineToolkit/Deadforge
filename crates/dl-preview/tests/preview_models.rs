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

/// The second tangent of a file runs up the picture, so that bumps are no dents.
#[test]
#[ignore = "reads the installed game"]
fn bitangents_run_up_the_picture() {
    let Some(game) = Game::open() else { return };
    let src = Bare(game);
    let sub = |a: &[f64], b: &[f64]| -> [f64; 3] { std::array::from_fn(|k| a[k] - b[k]) };
    for path in ["heroes_staging/haze/haze", "heroes_staging/viscous/viscous", "heroes_wip/inferno/inferno"] {
        let path = format!("models/{path}.vmdl_c");
        let glb = ModelSession::open(&src.resolve(&path).unwrap(), &path, &src).unwrap().glb(&src, 64).unwrap();
        let (j, bin) = chunks(&glb);
        let (mut up, mut all) = (0, 0);
        for p in j["meshes"].as_array().unwrap().iter().flat_map(|m| m["primitives"].as_array().unwrap()) {
            let a = &p["attributes"];
            if a["TANGENT"].is_null() || a["TEXCOORD_0"].is_null() {
                continue;
            }
            let [at, n, t, uv] = ["POSITION", "NORMAL", "TANGENT", "TEXCOORD_0"].map(|x| accessor(&j, bin, &a[x]));
            let corners: Vec<usize> = accessor(&j, bin, &p["indices"]).iter().map(|i| i[0] as usize).collect();
            for c in corners.as_chunks::<3>().0 {
                let (e, f) = (sub(&at[c[1]], &at[c[0]]), sub(&at[c[2]], &at[c[0]]));
                let [eu, ev, fu, fv] = [(1, 0), (1, 1), (2, 0), (2, 1)].map(|(i, k)| uv[c[i]][k] - uv[c[0]][k]);
                let det = eu * fv - fu * ev;
                if det.abs() < 1e-9 {
                    continue;
                }
                let (n, t) = (&n[c[0]], &t[c[0]]);
                let second: [f64; 3] = std::array::from_fn(|k| (n[(k + 1) % 3] * t[(k + 2) % 3] - n[(k + 2) % 3] * t[(k + 1) % 3]) * t[3]);
                // Down the picture is the way v grows.
                let down: f64 = (0..3).map(|k| (f[k] * eu - e[k] * fu) / det * second[k]).sum();
                (up, all) = (up + usize::from(down < 0.0), all + 1);
            }
        }
        println!("{path}: {up} of {all}");
        assert!(all > 1000 && up * 10 > all * 9, "{path}: {up} of {all}");
    }
}
