#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test")]

use super::*;
use s2_vpk::VpkArchive;
use std::fs::File;
use std::io::Write;
use std::time::Instant;

const HOST: Host = Host { settings: settings_in, folder: settings_in, color_texture: |_| None };

fn settings_in() -> PathBuf {
    std::env::temp_dir().join(format!("df_cache_home_{}", std::process::id()))
}

fn vpk(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> VpkArchive {
    let p = dir.join(name);
    let files: Vec<(String, Vec<u8>)> = files.iter().map(|(a, b)| (a.to_string(), b.to_vec())).collect();
    s2_vpk::write_vpk(&p, &files).unwrap();
    VpkArchive::open(&p).unwrap()
}
fn cache_in(dir: &Path) -> Arc<Cache> {
    let c = Arc::new(Cache::new(HOST));
    *c.config.lock().unwrap() = Some(Config { mode: Some(CacheMode::All), folder: Some(dir.to_path_buf()), ..Default::default() });
    c
}
/// The installed game; `None` without one.
fn game() -> Option<VpkArchive> {
    s2_testkit::Corpus::open().map(|c| VpkArchive::open(c.install().game_vpk()).unwrap())
}
/// A folder of this run alone.
fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn keeps_items_and_notices_changes() {
    let d = scratch("df_cache_test");
    let none = |_: &str| false;
    let game = || vpk(&d, "game_dir.vpk", &[("a/x.vtex_c", b"one"), ("a/y.vtex_c", b"two")]);
    let l = Arc::new(Layers::new(game(), None));
    let c = cache_in(&d);
    c.open_writer().unwrap();
    let src = Recorder::new(&l);
    src.resolve("a/x.vtex_c");
    src.resolve("a/gone.vtex_c");
    src.list_files("a", ".vtex_c");
    c.put("k".into(), b"hello", src.deps().unwrap()).unwrap();
    c.put("p".into(), b"plain", vec![]).unwrap();
    assert_eq!(c.get("k", &l, &none).unwrap(), b"hello");
    assert!(c.get("k", &l, &|p| p == "a/x.vtex_c").is_none(), "an edited file");
    assert!(cache_in(&d).open_writer().is_err(), "a second window");
    *c.writer.lock().unwrap() = None;

    // A crash in the middle of a line, then more items.
    File::options().append(true).open(d.join("game cache/index.txt")).unwrap().write_all(b"{\"k\":\"br").unwrap();
    let c = cache_in(&d);
    c.open_writer().unwrap();
    c.put("z".into(), b"more", vec![]).unwrap();
    *c.writer.lock().unwrap() = None;
    let c = cache_in(&d);
    for (k, v) in [("k", "hello"), ("p", "plain"), ("z", "more")] {
        assert_eq!(c.get(k, &l, &none).unwrap(), v.as_bytes());
    }
    // A mod that replaces the file, adds the missing one, or adds one to the folder.
    for f in ["a/x.vtex_c", "a/gone.vtex_c", "a/new.vtex_c"] {
        let l = Arc::new(Layers::new(vpk(&d, "mod_dir.vpk", &[(f, b"mod")]), Some(game())));
        assert!(c.get("k", &l, &none).is_none(), "{f}");
        assert!(c.get("p", &l, &none).is_some());
    }
    // What an older version kept is made again.
    let old = ["t:a/x.vtex_c", "m:a/x.vmdl_c", "d:a/x.vmdl_c", "i:00", "m2:a/x.vmdl_c", "d2:a/x.vmdl_c", "i2:00", "m3:a/x.vmdl_c", "d3:a/x.vmdl_c"];
    c.open_writer().unwrap();
    for k in old {
        c.put(k.into(), b"old", vec![]).unwrap();
    }
    *c.writer.lock().unwrap() = None;
    let c = cache_in(&d);
    assert!(old.iter().all(|k| c.get(k, &l, &none).is_none()) && c.get("p", &l, &none).is_some());
    assert_eq!(c.missing(&l, true).0.len(), 2);
    c.wipe().unwrap();
    assert!(!d.join("game cache").exists());
}

#[test]
fn a_stop_waits_until_the_filling_has_ended() {
    let d = scratch("df_cache_stop");
    // A model only the window can draw, and there is none: without a stop this never ends.
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
    let c = cache_in(&d);
    c.open_writer().unwrap();
    let running = c.begin().unwrap();
    let (told, tell) = std::sync::mpsc::channel();
    let told = Mutex::new(told);
    std::thread::scope(|s| {
        let filling = Filling { running, game: l.clone(), all: false };
        let ended = s.spawn(|| {
            filling.run(&|_, _| {
                let _ = held(&told).send(());
                ControlFlow::Continue(())
            })
        });
        tell.recv().unwrap();
        c.halt();
        assert_eq!(ended.join().unwrap(), Ended::Stopped);
        assert!(!*held(&c.running) && held(&c.writer).is_none());
    });
    assert_eq!((c.done.load(Relaxed), c.total.load(Relaxed)), (0, 1));
    drop(l);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_stop_while_the_filling_starts_is_not_lost() {
    let d = scratch("df_cache_early_stop");
    // Without a stop this never ends: only the window can draw the model.
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
    let c = cache_in(&d);
    let running = c.begin().unwrap();
    assert!(c.begin().is_none());
    std::thread::scope(|s| {
        let stopping = s.spawn(|| {
            let t = Instant::now();
            c.halt();
            t.elapsed()
        });
        while !c.stop.load(Relaxed) {
            std::thread::yield_now();
        }
        // The game is open only now.
        c.open_writer().unwrap();
        let filling = Filling { running, game: l.clone(), all: false };
        assert_eq!(filling.run(&|_, _| ControlFlow::Continue(())), Ended::Stopped);
        assert!(stopping.join().unwrap() < Duration::from_secs(30));
    });
    assert!(c.begin().is_some() && !c.stop.load(Relaxed), "it can start again");
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

/// Where a test keeps a worker in the middle of an item until it lets go.
struct Gate {
    reached: AtomicBool,
    open: AtomicBool,
}

impl Gate {
    const fn new() -> Self {
        Gate { reached: AtomicBool::new(false), open: AtomicBool::new(false) }
    }
    fn pass(&self) -> Option<String> {
        self.reached.store(true, Relaxed);
        until(|| self.open.load(Relaxed));
        Some("a/x.vtex_c".into())
    }
}

fn until(done: impl Fn() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < Duration::from_secs(50), "it never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

const MATERIAL: [(&str, &[u8]); 2] = [("a/x.vmat_c", b"material"), ("a/x.vtex_c", b"texture")];

#[test]
fn a_delete_does_not_wait_for_what_is_being_made() {
    static GATE: Gate = Gate::new();
    let settings: fn() -> PathBuf = || settings_in().with_extension("delete");
    let d = scratch("df_cache_delete");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &MATERIAL), None));
    let c = Arc::new(Cache::new(Host { settings, color_texture: |_| GATE.pass(), ..HOST }));
    *held(&c.config) = Some(Config { mode: Some(CacheMode::Pictures), folder: Some(d.clone()), ..Default::default() });
    let start = || c.start(|| Ok::<_, CacheError>(l.clone())).unwrap();
    let go_on = |_, _| ControlFlow::Continue(());
    let filling = start().unwrap();
    std::thread::scope(|s| {
        let ended = s.spawn(|| filling.run(&go_on));
        until(|| GATE.reached.load(Relaxed));
        c.delete().unwrap();
        assert!(*held(&c.running) && !d.join("game cache").exists());
        let now = c.info(true);
        assert_eq!((now.mode, now.done, now.total, now.bytes), (Some(CacheMode::Off), 0, 0, 0));
        // Asked for again at once: it waits until the old workers are gone.
        c.choose(CacheMode::Pictures).unwrap();
        let again = s.spawn(start);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!again.is_finished() && !d.join("game cache").exists());
        GATE.open.store(true, Relaxed);
        assert_eq!(ended.join().unwrap(), Ended::Stopped);
        assert_eq!(again.join().unwrap().unwrap().run(&go_on), Ended::Done);
    });
    assert!(held(&c.error).is_none() && c.missing(&l, false).0.is_empty());
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn a_delete_while_the_filling_starts_leaves_nothing() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("early");
    let d = scratch("df_cache_early_delete");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &MATERIAL), None));
    let c = Arc::new(Cache::new(Host { settings, ..HOST }));
    *held(&c.config) = Some(Config { mode: Some(CacheMode::Pictures), folder: Some(d.clone()), ..Default::default() });
    std::thread::scope(|s| {
        let mut deleting = None;
        // The game is open only after the delete was asked for.
        let filling = c.start(|| {
            deleting = Some(s.spawn(|| c.delete()));
            until(|| c.stop.load(Relaxed));
            Ok::<_, CacheError>(l.clone())
        });
        deleting.unwrap().join().unwrap().unwrap();
        assert_eq!(filling.unwrap().unwrap().run(&|_, _| ControlFlow::Continue(())), Ended::Stopped);
    });
    assert!(!d.join("game cache").exists() && !*held(&c.running));
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn what_is_being_made_at_a_stop_ends_there_and_is_made_the_next_time() {
    static GATE: Gate = Gate::new();
    let d = scratch("df_cache_cut_off");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &MATERIAL[..1]), None));
    let c = Arc::new(Cache::new(Host { color_texture: |_| GATE.pass(), ..HOST }));
    *held(&c.config) = Some(Config { mode: Some(CacheMode::Pictures), folder: Some(d.clone()), ..Default::default() });
    let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
    std::thread::scope(|s| {
        let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
        until(|| GATE.reached.load(Relaxed));
        let stopping = s.spawn(|| c.halt());
        until(|| c.stop.load(Relaxed));
        GATE.open.store(true, Relaxed);
        stopping.join().unwrap();
        assert_eq!(ended.join().unwrap(), Ended::Stopped);
    });
    assert_eq!((c.done.load(Relaxed), c.total.load(Relaxed)), (0, 1));
    assert_eq!(c.missing(&l, false).0, ["a/x.vmat_c"], "not kept as one with nothing to show");
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

/// The priority this thread has: -2 is the lowest, 0 is normal.
fn priority() -> i32 {
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadPriority(thread: isize) -> i32;
    }
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

#[test]
fn workers_give_way_until_they_are_to_end() {
    static GATE: Gate = Gate::new();
    static SEEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let settings: fn() -> PathBuf = || settings_in().with_extension("priority");
    let color_texture = |_: &[u8]| {
        // The thread that started this one lowers it.
        until(|| priority() == -2);
        let texture = GATE.pass();
        held(&SEEN).push(priority());
        texture
    };
    let d = scratch("df_cache_priority");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &MATERIAL[..1]), None));
    let c = Arc::new(Cache::new(Host { settings, color_texture, ..HOST }));
    *held(&c.config) = Some(Config { mode: Some(CacheMode::Pictures), folder: Some(d.clone()), ..Default::default() });
    let failed = CacheError::Stopped;
    let pause = || {
        // As `halt` starts; its wait would need the gate open.
        let _running = held(&c.running);
        c.ask_stop();
    };
    let ways: [(&str, &(dyn Fn() + Sync)); 4] = [
        ("pause", &pause),
        ("failed write", &|| c.fail(&failed)),
        ("broken off", &|| c.tell(&|_, _| ControlFlow::Break(()))),
        ("delete", &|| c.delete().unwrap()),
    ];
    for (what, stop) in ways {
        GATE.reached.store(false, Relaxed);
        GATE.open.store(false, Relaxed);
        held(&SEEN).clear();
        // Each start is a resume of what the last stop cut off.
        let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
        std::thread::scope(|s| {
            let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
            until(|| GATE.reached.load(Relaxed));
            stop();
            GATE.open.store(true, Relaxed);
            assert_ne!(ended.join().unwrap(), Ended::Done, "{what}");
        });
        assert_eq!(*held(&SEEN), [0], "{what}");
        assert!(held(&c.workers.0).is_empty(), "{what}");
    }
    // One that starts only after the stop does not step back.
    assert!(c.stop.load(Relaxed));
    std::thread::scope(|s| {
        s.spawn(|| {
            c.workers.step_back(vec![Thread::this()], &c.stop);
            assert_eq!(priority(), 0);
        });
    });
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn no_worker_needs_the_lock_that_a_stop_takes() {
    let d = scratch("df_cache_worker_lock");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vtex_c", b"one"), ("a/y.vtex_c", b"two")]), None));
    let c = cache_in(&d);
    let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
    std::thread::scope(|s| {
        let lock = held(&c.workers.0);
        let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
        // They start, make everything and end while someone else has it.
        until(|| c.total.load(Relaxed) == 2 && c.all_done());
        drop(lock);
        assert_eq!(ended.join().unwrap(), Ended::Done);
    });
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_stop_ends_a_model_between_its_pictures() {
    let d = scratch("df_cache_between_pictures");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
    let c = cache_in(&d);
    c.open_writer().unwrap();
    let mut glb = crate::glb::Glb::new();
    for png in [b"one", b"two", b"six"] {
        glb.picture(&format!("{png:?}"), png);
    }
    let glb = glb.finish(vec![]).unwrap();
    let make = |stop_at: usize| {
        c.stop.store(false, Relaxed); // as a start does
        let (src, mut asked) = (Recorder::until(&l, &c.stop), 0);
        src.resolve("a/x.vmdl_c");
        let made = glb_pack::split(&glb, |p| {
            asked += 1;
            c.stop.store(asked >= stop_at, Relaxed);
            c.put_picture(p, &src)
        });
        (asked, c.put_made(format!("{MODEL}a/x.vmdl_c"), made, src))
    };
    let pictures = || [&b"one"[..], b"two", b"six"].map(|png| c.get(&image_name(&glb_pack::Picture { png, alpha: false }), &l, &|_| false).is_some());
    let (asked, kept) = make(2);
    assert!(asked == 2 && matches!(kept, Err(CacheError::Stopped)));
    assert_eq!(pictures(), [true, false, false], "what was done stays");
    assert_eq!(c.missing(&l, true).2, ["a/x.vmdl_c"], "it is made the next time");
    let (asked, kept) = make(9);
    assert!(asked == 3 && kept.is_ok());
    assert_eq!(pictures(), [true; 3]);
    assert!(c.missing(&l, true).2.is_empty());
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_tidy_that_fails_leaves_the_cache_as_it_was() {
    let d = scratch("df_cache_tidy");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a", b"one")]), None));
    let get = |c: &Cache| c.get("k", &l, &|_| false);
    let c = cache_in(&d);
    c.open_writer().unwrap();
    c.put("k".into(), b"hello", vec![]).unwrap();
    *held(&c.writer) = None;
    // Mostly old data, so it is to be tidied.
    let folder = d.join("game cache");
    File::options().write(true).open(folder.join("data.bin")).unwrap().set_len(60 << 20).unwrap();
    for blocked in ["data.new", "index.new"] {
        std::fs::create_dir(folder.join(blocked)).unwrap();
        let c = cache_in(&d);
        let e = c.open_writer().unwrap_err().to_string();
        assert!(e.starts_with("The preload could not be tidied"), "{e}");
        assert_eq!(get(&c).unwrap(), b"hello");
        std::fs::remove_dir(folder.join(blocked)).unwrap();
        assert!(!folder.join("data.new").exists() && !folder.join("index.new").exists());
    }
    // The next time it goes through.
    let c = cache_in(&d);
    c.open_writer().unwrap();
    assert_eq!((get(&c).unwrap(), std::fs::metadata(folder.join("data.bin")).unwrap().len()), (b"hello".to_vec(), 5));
    drop(c);
    let c = cache_in(&d);
    assert_eq!(get(&c).unwrap(), b"hello");
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn nothing_is_written_after_a_failed_write() {
    let d = scratch("df_cache_full");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a", b"one")]), None));
    let get = |c: &Cache, k: &str| c.get(k, &l, &|_| false);
    let c = cache_in(&d);
    c.open_writer().unwrap();
    c.put("before".into(), b"here", vec![]).unwrap();
    held(&c.writer).as_mut().unwrap().settle().unwrap();
    // The bytes go in, the line of the index does not.
    held(&c.writer).as_mut().unwrap().index = File::open(d.join("game cache/index.txt")).unwrap();
    let e = c.put("cut".into(), b"half", vec![]).unwrap_err().to_string();
    assert!(e.starts_with("The preload could not be written"), "{e}");
    assert_eq!(c.put("after".into(), b"lost", vec![]).unwrap_err().to_string(), "stopped");
    assert_eq!(held(&c.error).as_ref(), Some(&e), "the reason stays");
    let c = cache_in(&d);
    c.open_writer().unwrap();
    c.put("next".into(), b"right", vec![]).unwrap();
    assert_eq!((get(&c, "before").unwrap(), get(&c, "next").unwrap()), (b"here".to_vec(), b"right".to_vec()));
    assert!(get(&c, "cut").is_none() && get(&c, "after").is_none());
    drop(c);
    std::fs::remove_dir_all(&d).unwrap();
}

/// Small pictures made the quick way look like the ones made from the full texture.
#[test]
#[ignore = "reads the installed game"]
fn quick_pictures_look_the_same() {
    let Some(v) = game() else { return };
    let l = Arc::new(Layers::new(v, None));
    let (mut quick, mut slow, mut n, mut off) = (0f64, 0f64, 0, vec![]);
    for p in l.top().entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vtex_c")).step_by(61) {
        let b = l.read(p).unwrap();
        let t = Instant::now();
        let a = crate::texture_small(&b, 256, opaque(p));
        quick += t.elapsed().as_secs_f64();
        let t = Instant::now();
        let z = if opaque(p) { crate::texture_to_png_opaque(&b, 256) } else { crate::texture_to_png(&b, 256) };
        slow += t.elapsed().as_secs_f64();
        let (Ok((a, _)), Ok(z)) = (a, z) else { continue };
        assert_eq!((a.source_width, a.source_height), (z.source_width, z.source_height), "{p}");
        let d = crate::picture_difference(&a.png, &z.png).unwrap();
        n += 1;
        if d > 6.0 {
            if let Some(dir) = std::env::var_os("DF_DUMP").map(PathBuf::from) {
                std::fs::write(dir.join(format!("{}_quick.png", off.len())), &a.png).unwrap();
                std::fs::write(dir.join(format!("{}_full.png", off.len())), &z.png).unwrap();
            }
            off.push((d, p.to_owned()));
        }
    }
    off.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!(
        "{n} pictures, quick {:.1} ms, full {:.1} ms, {} differ: {:?}",
        quick / n as f64 * 1e3,
        slow / n as f64 * 1e3,
        off.len(),
        &off[..off.len().min(8)]
    );
    assert!(off.len() * 50 < n, "too many look different");
}

/// The whole game, or every `DF_CACHE_STEP`th file of it, into the folder `DF_CACHE_FILL`.
#[test]
#[ignore = "reads the installed game"]
fn fills_from_the_game() {
    let Some(dir) = std::env::var_os("DF_CACHE_FILL").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let Some(v) = game() else { return };
    let l = Arc::new(Layers::new(v, None));
    let c = cache_in(&dir);
    c.open_writer().unwrap();
    let t = Instant::now();
    let (pics, _, models) = c.missing(&l, true);
    println!("{} pictures and {} models missing ({:?} to see)", pics.len(), models.len(), t.elapsed());
    let step: usize = std::env::var("DF_CACHE_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    for (what, list) in [("pictures", &pics), ("models", &models)] {
        let t = Instant::now();
        let from = c.writer.lock().unwrap().as_ref().unwrap().end;
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    c.workers.step_back(vec![Thread::this()], &c.stop);
                    while let Some(p) = list.get(next.fetch_add(step, Relaxed)) {
                        if what == "models" { c.make_model(&l, p) } else { c.make_picture(&l, p) }.unwrap();
                    }
                });
            }
        });
        let end = c.writer.lock().unwrap().as_ref().unwrap().end;
        println!("{what}: {:.2} GB in {:?}", (end - from) as f64 / 1e9, t.elapsed());
    }
    let (mut ok, mut empty, mut live, mut kept, mut worst) = (0, 0, 0f64, 0f64, 0f64);
    for p in l.top().entries().iter().map(|e| e.path()).filter(|p| p.ends_with(".vmdl_c")).step_by(97) {
        if !is_fresh(&reading(&c.store), &format!("{MODEL}{p}"), &l, &|_| false) {
            continue;
        }
        let t = Instant::now();
        let Some((sum, glb)) = c.model(p, &l, &|_| false) else {
            empty += 1;
            continue;
        };
        let k = t.elapsed().as_secs_f64();
        (kept, worst) = (kept + k, worst.max(k));
        let t = Instant::now();
        let src = Recorder::new(&l);
        let s = ModelSession::open(&l.read(p).unwrap(), p, &src).unwrap();
        let (sum2, glb2) = (s.summary(&src), s.glb(&src, 1024).unwrap());
        live += t.elapsed().as_secs_f64();
        assert_eq!(serde_json::to_string(&sum).unwrap(), serde_json::to_string(&sum2).unwrap(), "{p}");
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        assert!(glb.len() <= glb2.len() + 4096, "{p}: {} {}", glb.len(), glb2.len());
        ok += 1;
    }
    println!(
        "{ok} models checked, {empty} empty; made live {:.0} ms, kept {:.1} ms (slowest {:.0} ms)",
        live / ok as f64 * 1e3,
        kept / ok as f64 * 1e3,
        worst * 1e3
    );
}

#[test]
fn a_filling_ends_as_done_failed_or_stopped() {
    let d = scratch("df_cache_ends");
    // Neither reads as a texture, so each is kept as nothing to show.
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vtex_c", b"one"), ("a/y.vtex_c", b"two")]), None));
    let start = |c: &Arc<Cache>| c.start(|| Ok::<_, CacheError>(l.clone())).unwrap();
    let go_on = |_, _| ControlFlow::Continue(());

    let c = cache_in(&d);
    let filling = start(&c).unwrap();
    assert!(start(&c).is_none(), "it is being filled");
    assert_eq!(filling.run(&go_on), Ended::Done);
    assert_eq!((c.done.load(Relaxed), c.total.load(Relaxed)), (2, 2));
    // Nothing is missing now, and a break then is no stop.
    assert_eq!(start(&c).unwrap().run(&|_, _| ControlFlow::Break(())), Ended::Done);

    c.wipe().unwrap();
    let filling = start(&c).unwrap();
    held(&c.writer).as_mut().unwrap().index = File::open(d.join("game cache/index.txt")).unwrap();
    assert!(matches!(filling.run(&go_on), Ended::Failed(e) if e.starts_with("The preload could not be written")));

    c.wipe().unwrap();
    assert_eq!(start(&c).unwrap().run(&|_, _| ControlFlow::Break(())), Ended::Stopped);
    assert!(!*held(&c.running) && held(&c.writer).is_none());

    // A game that does not open leaves it ready for the next start.
    let e = c.start(|| Err(CacheError::Stopped)).err().unwrap();
    assert_eq!(e.to_string(), "stopped");
    assert!(start(&c).is_some());
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn the_choice_and_the_folder_are_kept() {
    let c = Arc::new(Cache::new(HOST));
    assert!(c.start(|| -> Result<_, CacheError> { panic!("not asked for") }).unwrap().is_none());
    c.choose(CacheMode::Pictures).unwrap();
    assert_eq!(Cache::new(HOST).info(true).mode, Some(CacheMode::Pictures));
    assert_eq!(c.move_to(Some(&settings_in().join("gone"))).unwrap_err().to_string(), "That folder is not there.");
    let d = scratch("df_cache_moved");
    c.move_to(Some(&d)).unwrap();
    assert_eq!(c.dir(), d.join("Deadforge").join("game cache"));
    c.delete().unwrap();
    let kept = std::fs::read_to_string(settings_in().join("cache.json")).unwrap();
    assert!(kept.contains(r#""mode": "off""#), "{kept}");
    // A choice of another version.
    std::fs::write(settings_in().join("cache.json"), r#"{"mode":"some","folder":"C:/x"}"#).unwrap();
    let other = Cache::new(HOST).config();
    assert_eq!((other.mode, other.folder), (None, Some("C:/x".into())));
    c.set_config(|_| ()).unwrap();
    assert_eq!(Cache::new(HOST).info(false).mode, Some(CacheMode::Off));
    std::fs::remove_dir_all(settings_in()).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
}

/// A cache in the folder `old`, with something kept.
fn filled(d: &Path, settings: fn() -> PathBuf) -> (Cache, PathBuf) {
    let c = Cache::new(Host { settings, folder: settings, color_texture: |_| None });
    let old = d.join("old");
    std::fs::create_dir(&old).unwrap();
    c.move_to(Some(&old)).unwrap();
    c.open_writer().unwrap();
    c.put("k".into(), b"hello", vec![]).unwrap();
    *held(&c.writer) = None;
    (c, old.join("Deadforge").join("game cache"))
}

#[test]
fn a_folder_that_takes_no_files_costs_nothing() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("refused");
    let d = scratch("df_cache_refused");
    let (c, dir) = filled(&d, settings);
    let kept = || (c.dir() == dir, store::size(&dir) > 0, reading(&c.store).bytes("k"));
    let all = (true, true, Some(b"hello".to_vec()));
    let new = d.join("new");
    std::fs::create_dir(&new).unwrap();
    // A file is where its folder would be.
    std::fs::write(new.join("Deadforge"), "").unwrap();
    let refused = c.move_to(Some(&new)).unwrap_err();
    assert!(refused.to_string().starts_with("Deadforge cannot write to that folder, so nothing was changed: "), "{refused}");
    assert_eq!(kept(), all);
    std::fs::remove_file(new.join("Deadforge")).unwrap();
    // Too small a drive.
    let small = c.check(&new.join("Deadforge").join("game cache"), u64::MAX).unwrap_err().to_string();
    assert!(small.starts_with("There is not enough space on that drive, so nothing was changed: the preload needs "), "{small}");
    assert_eq!(std::fs::read_dir(&new).unwrap().count(), 0, "a look leaves nothing behind");
    // The choice cannot be saved.
    let part = settings().join("cache.json.part");
    std::fs::create_dir(&part).unwrap();
    assert!(c.move_to(Some(&new)).is_err());
    assert_eq!(kept(), all);
    std::fs::remove_dir(&part).unwrap();
    c.move_to(Some(&new)).unwrap();
    assert_eq!((c.dir(), dir.exists()), (new.join("Deadforge").join("game cache"), false));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn a_move_takes_the_empty_folder_it_made_along() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("emptied");
    let d = scratch("df_cache_emptied");
    let (c, dir) = filled(&d, settings);
    let old = dir.parent().unwrap();
    let to = |name: &str| {
        let new = d.join(name);
        std::fs::create_dir_all(&new).unwrap();
        c.move_to(Some(&new)).unwrap();
        c.open_writer().unwrap();
        *held(&c.writer) = None;
        new.join("Deadforge")
    };
    let second = to("second");
    assert_eq!((old.exists(), d.join("old").exists()), (false, true), "only what was made for it goes");
    // Something else is in it.
    std::fs::write(second.join("mine.txt"), "").unwrap();
    let theirs = d.join("third").join("Deadforge");
    std::fs::create_dir_all(&theirs).unwrap();
    assert_eq!(to("third"), theirs);
    assert!(second.join("mine.txt").exists());
    // The user had this one before.
    to("fourth");
    assert_eq!((theirs.exists(), theirs.join("game cache").exists()), (true, false));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn a_move_never_removes_a_link() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("linked");
    let usual: fn() -> PathBuf = || settings_in().with_extension("linked").join("Deadforge");
    let d = scratch("df_cache_linked");
    let folder = |name: &str| {
        let p = d.join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    let junction = |link: &Path, to: &Path| {
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(to).output();
        made.is_ok_and(|o| o.status.success())
    };
    let is_link = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink());
    std::fs::create_dir_all(settings()).unwrap();
    let behind = folder("behind");
    std::fs::write(behind.join("mine.txt"), "").unwrap();
    if junction(&usual(), &behind) {
        let c = Cache::new(Host { settings, folder: usual, color_texture: |_| None });
        let first = folder("first");
        c.move_to(Some(&first)).unwrap();
        assert!(is_link(&usual()) && behind.join("mine.txt").exists());
        // The files themselves are behind one, in an empty folder.
        let files = folder("first/Deadforge").join("game cache");
        assert!(junction(&files, &folder("empty")));
        c.move_to(Some(&folder("second"))).unwrap();
        assert!(is_link(&files));
        // What this one leads to is gone.
        let lost = folder("third").join("Deadforge");
        assert!(junction(&lost, &folder("gone")));
        std::fs::remove_dir(d.join("gone")).unwrap();
        assert!(c.move_to(Some(&d.join("third"))).is_err() && is_link(&lost));
    } else {
        eprintln!("no link can be made here");
    }
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn old_files_that_stay_do_not_keep_the_old_folder() {
    use std::os::windows::fs::OpenOptionsExt;
    let settings: fn() -> PathBuf = || settings_in().with_extension("left");
    let d = scratch("df_cache_left");
    let (c, dir) = filled(&d, settings);
    let open = File::options().read(true).share_mode(1).open(dir.join("index.txt")).unwrap();
    let left = c.move_to(Some(&d)).unwrap_err().to_string();
    assert!(left.starts_with("The folder is changed, but the old files could not be deleted: "), "{left}");
    assert_eq!(c.dir(), d.join("Deadforge").join("game cache"));
    drop((open, c));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn the_folder_it_is_in_can_be_picked_by_any_name() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("same");
    let d = scratch("df_cache_same");
    let (c, dir) = filled(&d, settings);
    let spelled = |p: &Path| {
        let p = p.display().to_string();
        [p.clone(), format!("{p}\\"), p.to_uppercase(), p.to_lowercase(), p.replace('\\', "/"), format!("{p}\\.")]
    };
    for up in dir.ancestors().take(3) {
        for name in spelled(up) {
            c.move_to(Some(Path::new(&name))).unwrap();
            assert_eq!((c.dir(), store::size(&dir) > 0), (dir.clone(), true), "{name}");
        }
    }
    // Nor is one made for it elsewhere put into itself.
    let other = d.join("Deadforge").join("game cache");
    std::fs::create_dir_all(&other).unwrap();
    c.move_to(Some(&other)).unwrap();
    assert_eq!(c.dir(), other);
    // The usual place, picked by hand.
    c.move_to(None).unwrap();
    let usual = c.dir();
    std::fs::create_dir_all(&usual).unwrap();
    c.move_to(Some(&settings())).unwrap();
    assert_eq!((c.dir(), c.config().folder), (usual, None));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn what_was_not_on_the_drive_is_forgotten() {
    let d = scratch("df_cache_power_cut");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a", b"one")]), None));
    let get = |c: &Cache, k: &str| c.get(k, &l, &|_| false);
    let put = |k: &str, b: &[u8]| {
        let c = cache_in(&d);
        c.open_writer().unwrap();
        c.put(k.into(), b, vec![]).unwrap();
        *held(&c.writer) = None;
    };
    put("k", b"hello");
    let (data, index) = (d.join("game cache/data.bin"), d.join("game cache/index.txt"));
    let append = |p: &Path, b: &[u8]| File::options().append(true).open(p).unwrap().write_all(b).unwrap();
    // The line reached the drive, its bytes did not.
    append(&data, &[0; 4]);
    append(&index, b"{\"k\":\"cut\",\"o\":5,\"l\":4,\"d\":[]}\n");
    let c = cache_in(&d);
    assert_eq!(get(&c, "k").unwrap(), b"hello");
    assert!(get(&c, "cut").is_none());
    drop(c);
    // Later marks do not bring it back.
    put("z", b"more");
    let c = cache_in(&d);
    assert_eq!((get(&c, "k").unwrap(), get(&c, "z").unwrap()), (b"hello".to_vec(), b"more".to_vec()));
    assert!(get(&c, "cut").is_none());
    drop(c);
    // An index of an older version has no marks and is used as it is.
    std::fs::write(&index, "{\"k\":\"k\",\"o\":0,\"l\":5,\"d\":[]}\n").unwrap();
    put("y", b"new");
    let c = cache_in(&d);
    assert_eq!((get(&c, "k").unwrap(), get(&c, "y").unwrap()), (b"hello".to_vec(), b"new".to_vec()));
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn nothing_is_kept_of_a_game_updated_meanwhile() {
    let d = scratch("df_cache_update");
    let files: [(&str, &[u8]); 2] = [("a/x.vtex_c", b"one"), ("a/y.vtex_c", b"two")];
    drop(vpk(&d, "game_dir.vpk", &files));
    // The bytes of the first are others now, the list is the old one.
    let mut b = std::fs::read(d.join("game_dir.vpk")).unwrap();
    let at = b.windows(3).rposition(|w| w == b"one").unwrap();
    b[at..at + 3].copy_from_slice(b"new");
    std::fs::write(d.join("game_dir.vpk"), b).unwrap();
    let l = Arc::new(Layers::new(VpkArchive::open(d.join("game_dir.vpk")).unwrap(), None));
    let c = cache_in(&d);
    let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
    assert_eq!(filling.run(&|_, _| ControlFlow::Continue(())), Ended::Done);
    assert_eq!(c.missing(&l, true).0, ["a/x.vtex_c"]);
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_choice_that_cannot_be_written_leaves_the_old_one() {
    let host = Host { settings: || settings_in().with_extension("part"), ..HOST };
    let dir = (host.settings)();
    Cache::new(host).choose(CacheMode::Pictures).unwrap();
    std::fs::create_dir(dir.join("cache.json.part")).unwrap();
    let c = Cache::new(host);
    assert!(c.choose(CacheMode::All).is_err());
    assert_eq!((c.info(true).mode, Cache::new(host).info(true).mode), (Some(CacheMode::Pictures), Some(CacheMode::Pictures)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn turning_off_stops_it_also_when_that_cannot_be_saved() {
    let settings: fn() -> PathBuf = || settings_in().with_extension("off");
    let d = scratch("df_cache_off");
    // Only the window can draw the model, so it never ends by itself.
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model")]), None));
    let c = Arc::new(Cache::new(Host { settings, folder: settings, color_texture: |_| None }));
    c.choose(CacheMode::Pictures).unwrap();
    let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
    std::fs::create_dir(settings().join("cache.json.part")).unwrap();
    std::thread::scope(|s| {
        let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
        until(|| c.total.load(Relaxed) == 1);
        let failed = c.choose(CacheMode::Off).is_err();
        let running = *held(&c.running);
        c.halt();
        assert_eq!((failed, running, ended.join().unwrap()), (true, false, Ended::Stopped));
    });
    assert_eq!(c.info(true).mode, Some(CacheMode::Pictures));
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}

#[test]
fn a_pause_holds_until_the_user_goes_on() {
    let d = scratch("df_cache_pause");
    let home = d.join("home");
    static HOME: Mutex<Option<PathBuf>> = Mutex::new(None);
    *held(&HOME) = Some(home.clone());
    let at = || held(&HOME).clone().unwrap();
    let open = || Arc::new(Cache::new(Host { settings: at, folder: at, color_texture: |_| None }));
    // Only the window can draw the model, so it never ends by itself.
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &[("a/x.vmdl_c", b"model"), ("a/y.vtex_c", b"picture")]), None));
    let c = open();
    c.choose(CacheMode::Pictures).unwrap();
    c.pause().unwrap();
    assert!(!c.is_paused(), "nothing ran");
    let run = |c: &Arc<Cache>, end: &dyn Fn()| {
        let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
        std::thread::scope(|s| {
            let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
            until(|| c.done.load(Relaxed) == 1);
            end();
            assert_eq!(ended.join().unwrap(), Ended::Stopped);
        });
    };
    run(&c, &|| c.pause().unwrap());
    drop(c);

    // The app starts again.
    let c = open();
    assert!(c.is_paused());
    let counts = |c: &Cache| {
        let now = c.info(true);
        (now.done, now.total)
    };
    assert_eq!(counts(&c), (1, 2), "known before it is counted");
    c.count(&l);
    assert_eq!((c.done.load(Relaxed), c.total.load(Relaxed), *held(&c.running)), (1, 2, false));
    // A stop that is no pause.
    run(&c, &|| c.halt());
    drop(c);
    let c = open();
    assert!(!c.is_paused(), "it was asked to go on");
    run(&c, &|| c.pause().unwrap());
    // Another folder has none of it yet, before a restart and after.
    let other = d.join("other");
    std::fs::create_dir(&other).unwrap();
    c.move_to(Some(&other)).unwrap();
    assert_eq!((counts(&c), counts(&open()), open().is_paused()), ((0, 2), (0, 2), true));
    // Neither paused nor running.
    run(&c, &|| c.halt());
    c.move_to(Some(&other)).unwrap();
    assert_eq!(counts(&c), (1, 2), "it is there already");
    c.move_to(None).unwrap();
    assert_eq!((counts(&c), c.is_paused()), ((0, 2), false));
    // Turned off: it ends and is not paused, and what is made stays.
    run(&c, &|| c.choose(CacheMode::Off).unwrap());
    assert_eq!((open().info(true).mode, c.is_paused(), open().is_paused()), (Some(CacheMode::Off), false, false));
    c.choose(CacheMode::Pictures).unwrap();
    let again = open();
    again.count(&l);
    assert_eq!(counts(&again), (1, 2), "it goes on from there");
    drop(again);
    c.delete().unwrap();
    assert!(!c.is_paused() && !open().is_paused());
    assert_eq!((counts(&c), counts(&open())), ((0, 0), (0, 0)));
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_pause_is_written_before_the_workers_have_ended() {
    static GATE: Gate = Gate::new();
    let settings: fn() -> PathBuf = || settings_in().with_extension("pausing");
    let host = Host { settings, folder: settings, color_texture: |_| GATE.pass() };
    let d = scratch("df_cache_pausing");
    let l = Arc::new(Layers::new(vpk(&d, "game_dir.vpk", &MATERIAL[..1]), None));
    let c = Arc::new(Cache::new(host));
    c.choose(CacheMode::Pictures).unwrap();
    // Closed in the middle, it starts paused; done by the end of the wait, it does not.
    for done in [false, true] {
        GATE.reached.store(false, Relaxed);
        GATE.open.store(false, Relaxed);
        let filling = c.start(|| Ok::<_, CacheError>(l.clone())).unwrap().unwrap();
        let (written, waiting) = std::thread::scope(|s| {
            let ended = s.spawn(|| filling.run(&|_, _| ControlFlow::Continue(())));
            until(|| GATE.reached.load(Relaxed));
            let pausing = s.spawn(|| c.pause());
            let written = (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                Cache::new(host).is_paused()
            });
            let waiting = !pausing.is_finished();
            if done {
                c.one_done(PICTURES);
            }
            GATE.open.store(true, Relaxed);
            pausing.join().unwrap().unwrap();
            ended.join().unwrap();
            (written, waiting)
        });
        assert!(written && waiting, "written {written}, still waiting {waiting}");
        assert_eq!(Cache::new(host).is_paused(), !done);
    }
    drop((c, l));
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(settings()).unwrap();
}
