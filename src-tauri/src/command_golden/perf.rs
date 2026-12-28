//! Timings of today's commands through the same harness, written down for later plans (not asserted).
//! `DEADFORGE_PERF_FILE=<file> cargo test --release -p deadlock-tool command_golden::perf::measure_command_performance -- --ignored --exact --test-threads=1`

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use tauri::ipc::InvokeBody;

use super::harness::{invoke, Harness};
use super::inputs::{self, HERO_MODEL, SWAP_SOURCE};
use super::sandbox::Sandbox;

const RUNS: usize = 5;
const HEROES: [&str; 3] = [HERO_MODEL, "models/heroes_wip/abrams/abrams.vmdl_c", "models/heroes_staging/warden/warden.vmdl_c"];
/// A model swap of about 34 MB, for the costs that grow with the edits held.
const BIG_SWAP: &str = "models/abilities/ice_dome.vmdl_c";
const CARD: &str = "panorama/images/heroes/inferno_card_psd.vtex_c";

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn timed(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    ms(t.elapsed())
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[derive(Default)]
struct Report(Vec<String>);

impl Report {
    fn runs(&mut self, name: &str, runs: Vec<f64>) {
        let each: Vec<String> = runs.iter().map(|r| format!("{r:.2}")).collect();
        self.0.push(format!("{name}: median {:.2} ms (runs {})", median(runs), each.join(", ")));
    }
    fn line(&mut self, text: String) {
        self.0.push(text);
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    lo: u32,
    hi: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryCounters {
    cb: u32,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    rest: [usize; 6],
}

#[repr(C)]
#[derive(Default)]
struct MemoryStatus {
    length: u32,
    load: u32,
    total_phys: u64,
    rest: [u64; 6],
}

extern "system" {
    fn GetCurrentProcess() -> isize;
    fn GetProcessTimes(p: isize, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GetSystemTimePreciseAsFileTime(t: *mut FileTime);
    fn K32GetProcessMemoryInfo(p: isize, counters: *mut MemoryCounters, cb: u32) -> i32;
    fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
}

/// Time since this process was created.
fn since_process_start() -> Duration {
    let (mut c, mut e, mut k, mut u, mut now) = Default::default();
    unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        GetSystemTimePreciseAsFileTime(&mut now);
    }
    let t = |f: FileTime| (u64::from(f.hi) << 32) | u64::from(f.lo);
    Duration::from_nanos((t(now) - t(c)) * 100)
}

/// The most memory this process has had in use, in bytes.
fn peak_memory() -> usize {
    let mut m = MemoryCounters { cb: std::mem::size_of::<MemoryCounters>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb) };
    m.peak_working_set
}

fn total_memory() -> u64 {
    let mut s = MemoryStatus { length: std::mem::size_of::<MemoryStatus>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut s) };
    s.total_phys
}

/// Runs this test binary's probe in a new process and returns the numbers it prints.
fn probe(kind: &str) -> Vec<f64> {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["command_golden::perf::perf_probe", "--ignored", "--exact", "--nocapture", "--test-threads=1"])
        .env("DEADFORGE_PERF_PROBE", kind)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find_map(|l| l.split_once("perf-probe-result: ").map(|(_, r)| r)).unwrap_or_else(|| panic!("probe {kind} failed:\n{text}"));
    line.split_whitespace().map(|x| x.parse().unwrap()).collect()
}

fn open(h: &Harness, mod_vpk: &Path, game: &Path) {
    h.call("open_vpk", json!({ "path": mod_vpk, "gamePath": game, "discard": true })).ok();
}

/// One measurement in a fresh process: `cold` = start to the first `edit_state` reply; `pack` = scenario 5's pack.
#[test]
#[ignore = "run by measure_command_performance"]
fn perf_probe() {
    let Ok(kind) = std::env::var("DEADFORGE_PERF_PROBE") else { return };
    if kind == "cold" {
        let h = Harness::new();
        h.call("edit_state", json!({})).ok();
        println!("perf-probe-result: {:.2}", ms(since_process_start()));
        return;
    }
    let corpus = s2_testkit::Corpus::open().unwrap();
    let sb = Sandbox::new(std::env::temp_dir().join(format!("deadforge-perf-probe-{}", std::process::id())));
    let inp = inputs::make(&corpus.install().game_vpk(), &sb.inputs());
    let h = Harness::new();
    open(&h, &inp.mod_vpk, &inp.game);
    h.call("model_replace", json!({ "target": HERO_MODEL, "source": inp.source_vpk, "model": SWAP_SOURCE })).ok();
    h.call("texture_image", json!({ "path": inp.swap_material, "pngPath": inp.png })).ok();
    let groups: serde_json::Map<String, Value> = h.call("phys_read", json!({ "path": HERO_MODEL })).ok()["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (g["id"].as_str().unwrap().to_string(), json!({ "on": true, "stiffness": 0.5, "gravity": 2.0, "radius": 1.5, "weight": 1.0, "friction": 1.0 }))
        })
        .collect();
    h.call("phys_apply", json!({ "path": HERO_MODEL, "settings": { "groups": groups } })).ok();
    let clips = h.call("anim_clips", json!({ "skeleton": "models/heroes_staging/haze/haze.vnmskel" }));
    let clip = clips.ok().as_array().unwrap().iter().find(|x| x["embedded"].is_null() && x["head_turn"].is_number()).unwrap()["clip"].clone();
    h.call("anim_soften", json!({ "skeleton": "models/heroes_staging/haze/haze.vnmskel", "clip": clip, "on": true, "embedded": null })).ok();
    let p = inputs::sorted(&s2_vpk::VpkArchive::open(&inp.mod_vpk).unwrap(), inputs::PARTICLES, ".vpcf_c")[1].clone();
    h.call("vfx_apply", json!({ "paths": [p], "recolor": { "mode": "shift", "t": { "hue": 120.0, "sat": 1.2, "val": 0.9 } } })).ok();
    let out = sb.out().join("full_dir.vpk");
    let before = peak_memory();
    let t = timed(|| {
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": false, "omitBundledMedia": false })).ok();
    });
    let after = peak_memory();
    let v = s2_vpk::VpkArchive::open(&out).unwrap();
    let largest = v.entries().iter().map(|e| e.size()).max().unwrap_or(0);
    let index = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) - v.entries().iter().map(|e| e.size()).sum::<u64>();
    println!("perf-probe-result: {t:.2} {before} {after} {largest} {index}");
    drop((v, h));
    let root = sb.root.clone();
    drop(sb);
    let _ = std::fs::remove_dir_all(root);
}

/// The game's own pictures of heroes, as the thumbnail grid of the Images page asks for them.
fn grid(h: &Harness) -> Vec<String> {
    let r = h.call("search_vpk", json!({ "query": "panorama/images/heroes/", "game": true }));
    let mut paths: Vec<String> =
        r.ok()["rows"].as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap().to_string()).filter(|p| p.ends_with(".vtex_c")).collect();
    paths.sort();
    paths.truncate(100);
    paths
}

#[test]
#[ignore = "reads the installed game; run with --release"]
fn measure_command_performance() {
    let Some(file) = std::env::var_os("DEADFORGE_PERF_FILE").map(PathBuf::from) else {
        eprintln!("skipped: set DEADFORGE_PERF_FILE");
        return;
    };
    let Some(corpus) = s2_testkit::Corpus::open() else { return };
    let mut r = Report::default();
    r.line(format!("game build {:?}", corpus.install().build_id()));
    r.line(format!("profile {}", if cfg!(debug_assertions) { "debug" } else { "release" }));
    r.line(format!("cpu {}", std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()));
    r.line(format!("logical cores {}", std::thread::available_parallelism().map_or(0, |n| n.get())));
    r.line(format!("memory {:.1} GB", total_memory() as f64 / 1e9));
    r.runs("cold start (process start to first edit_state, mock runtime)", (0..RUNS).map(|_| probe("cold")[0]).collect());

    assert!(crate::install::since(&dl_data::newest().paths.install.exe).is_none(), "close Deadlock first");
    let real = super::sandbox::real_places(corpus.install().root());
    let before = super::sandbox::Listing::of(&real);
    let sb = Sandbox::new(std::env::temp_dir().join(format!("deadforge-perf-{}", std::process::id())));
    let sandbox_root = sb.root.clone();
    // The app and harness are gone when this ends, before the sandbox is.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let inp = inputs::make(&corpus.install().game_vpk(), &sb.inputs());
        let h = Harness::new();
        r.runs("open_vpk with the game", (0..RUNS).map(|_| timed(|| open(&h, &inp.mod_vpk, &inp.game))).collect());
        for q in ["", "abrams", ".vmdl_c"] {
            r.runs(
                &format!("search_vpk {q:?} with the game"),
                (0..RUNS).map(|_| timed(|| drop(h.call("search_vpk", json!({ "query": q, "game": true }))))).collect(),
            );
        }
        for hero in HEROES {
            let cold = (0..RUNS)
                .map(|_| {
                    open(&h, &inp.mod_vpk, &inp.game);
                    timed(|| drop(h.call("model_open", json!({ "path": hero })).ok().clone()))
                })
                .collect();
            r.runs(&format!("model_open {hero} cold"), cold);
            r.runs(&format!("model_open {hero} warm"), (0..RUNS).map(|_| timed(|| drop(h.call("model_open", json!({ "path": hero })).ok().clone()))).collect());
        }

        let pictures = grid(&h);
        let (mut whole, mut state) = (Vec::new(), Vec::new());
        for _ in 0..RUNS {
            let t = Instant::now();
            let mut asked = 0.0;
            std::thread::scope(|s| {
                for p in &pictures {
                    let w = h.window();
                    s.spawn(move || drop(invoke(&w, "preview_texture", InvokeBody::Json(json!({ "path": p, "maxDim": 256, "opaque": false })), &[])));
                }
                std::thread::sleep(Duration::from_millis(20));
                asked = timed(|| drop(h.call("edit_state", json!({})).ok().clone()));
            });
            whole.push(ms(t.elapsed()));
            state.push(asked);
        }
        r.runs(&format!("thumbnail grid: {} preview_texture at 256 at once", pictures.len()), whole);
        r.runs("edit_state sent during the grid", state);

        let big = sb.inputs().join("big_source_dir.vpk");
        let game = s2_vpk::VpkArchive::open(&inp.game).unwrap();
        let g = dl_model::model_swap::gather(BIG_SWAP, BIG_SWAP, |p| game.get(p).and_then(|e| game.read(e).ok())).unwrap();
        let held: usize = g.files.values().map(Vec::len).sum();
        s2_vpk::write_vpk(&big, &g.files.into_iter().collect::<Vec<_>>()).unwrap();
        open(&h, &inp.mod_vpk, &inp.game);
        h.call("model_replace", json!({ "target": HERO_MODEL, "source": big, "model": BIG_SWAP })).ok();
        r.line(format!("model swap held for the next two: {BIG_SWAP}, {held} bytes"));
        r.runs("undo_checkpoint", (0..RUNS).map(|_| timed(|| drop(h.call("undo_checkpoint", json!({ "label": "recolor" }))))).collect());
        let particle = inputs::sorted(&s2_vpk::VpkArchive::open(&inp.mod_vpk).unwrap(), inputs::PARTICLES, ".vpcf_c")[1].clone();
        let saves = (0..RUNS)
            .map(|i| {
                h.call(
                    "vfx_apply",
                    json!({ "paths": [particle], "recolor": { "mode": "shift", "t": { "hue": 10.0 * (i + 1) as f64, "sat": 1.0, "val": 1.0 } } }),
                )
                .ok();
                timed(|| drop(h.call("edits_save", json!({})).ok().clone()))
            })
            .collect();
        r.runs("edits_save after one more small edit", saves);

        let packs: Vec<Vec<f64>> = (0..RUNS).map(|_| probe("pack")).collect();
        r.runs("pack_vpk of scenario 5 (whole mod)", packs.iter().map(|p| p[0]).collect());
        let p = &packs[0];
        r.line(format!("pack process peak memory: {:.1} MB before the pack, {:.1} MB after", p[1] / 1e6, p[2] / 1e6));
        r.line(format!("pack largest file {} bytes, index {} bytes", p[3], p[4]));

        open(&h, &inp.mod_vpk, &inp.game);
        for (name, cmd, args) in [
            ("preview_texture 256", "preview_texture", json!({ "path": CARD, "maxDim": 256 })),
            ("preview_texture 2048", "preview_texture", json!({ "path": CARD, "maxDim": 2048 })),
            (
                "vfx_raw",
                "vfx_raw",
                json!({ "path": inputs::sorted(&game, inputs::PARTICLES, ".vpcf_c").into_iter().max_by_key(|p| game.get(p).map(|e| e.size())).unwrap() }),
            ),
            ("search_vpk \"\" with the game", "search_vpk", json!({ "query": "", "game": true })),
        ] {
            r.line(format!("payload {name}: {} bytes", h.reply_len(cmd, args)));
        }
    }));
    drop(sb);
    let changed = super::sandbox::Listing::of(&real).changes(&before);
    assert!(changed.is_empty(), "written outside the sandbox: {changed:#?}");
    if let Err(panic) = run {
        std::panic::resume_unwind(panic);
    }
    let _ = std::fs::remove_dir_all(sandbox_root);
    std::fs::write(&file, r.0.join("\n") + "\n").unwrap();
    println!("{}", r.0.join("\n"));
}
