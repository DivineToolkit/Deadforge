//! Models built for the viewer and the pages, kept while the files they were made from stand.

use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use s2_texture::{Pixels, Texture};
use s2_vpk::VpkArchive;
use tauri::ipc::Response;

use super::held;

/// Where the game tries out its heroes, and what a camera in the middle of it sees.
const PLACE: &str = "maps/hero_testing.vpk";
const PLACE_AROUND: &str = "maps/hero_testing/cubemaps/env_cubemap_array.vtex_c";
const PLACE_SIDE: u32 = 256;

/// The six sides of the place that models reflect, as half floats. Empty where the game has none.
#[tauri::command(async)]
pub fn preview_place() -> Response {
    let around = super::extra::game_pak().and_then(|p| place(&VpkArchive::open(p.parent()?.join(PLACE)).ok()?));
    Response::new(around.unwrap_or_default())
}

fn place(map: &VpkArchive) -> Option<Vec<u8>> {
    let file = map.read(map.get(PLACE_AROUND)?).ok()?;
    let texture = Texture::parse(&file).ok()?;
    let mut out = Vec::new();
    for side in 0..6 {
        match texture.decode(0, side).ok()? {
            i if (i.width, i.height) != (PLACE_SIDE, PLACE_SIDE) => return None,
            i => match i.pixels {
                Pixels::Rgba16F(p) => out.extend(p.into_iter().flat_map(u16::to_le_bytes)),
                _ => return None,
            },
        }
    }
    Some(out)
}

/// How many are kept.
const KEPT: usize = 4;

pub struct Previews<T> {
    all: Mutex<All<T>>,
    /// Rung when a model is built, or its files changed.
    built: Condvar,
}

struct All<T> {
    /// Counts the changes of the files.
    no: u64,
    /// The one asked for last is last.
    kept: Vec<(String, Arc<T>)>,
    /// Being built right now, and from which files.
    building: BTreeSet<(u64, String)>,
}

impl<T> Default for Previews<T> {
    fn default() -> Self {
        Previews { all: Mutex::new(All { no: 0, kept: Vec::new(), building: BTreeSet::new() }), built: Condvar::new() }
    }
}

impl<T> All<T> {
    fn get(&mut self, path: &str) -> Option<Arc<T>> {
        let i = self.kept.iter().position(|(p, _)| p == path)?;
        let hit = self.kept.remove(i);
        let out = hit.1.clone();
        self.kept.push(hit);
        Some(out)
    }
}

impl<T> Previews<T> {
    pub fn get(&self, path: &str) -> Option<Arc<T>> {
        held(&self.all).get(path)
    }

    /// The files changed: what was built is old, and so is what is being built.
    pub fn clear(&self) {
        let mut all = held(&self.all);
        all.no += 1;
        all.kept.clear();
        self.built.notify_all();
    }

    /// The model at `path`: the kept one, the one being built, or else the one `build` makes.
    pub fn once(&self, path: &str, build: impl FnOnce() -> Result<Arc<T>, String>) -> Result<Arc<T>, String> {
        let mut all = held(&self.all);
        let key = loop {
            if let Some(p) = all.get(path) {
                return Ok(p);
            }
            let key = (all.no, path.to_string());
            if !all.building.contains(&key) {
                break key;
            }
            all = self.built.wait(all).unwrap_or_else(PoisonError::into_inner);
        };
        all.building.insert(key.clone());
        drop(all);
        let building = Building(self, key);
        let made = build()?;
        let mut all = held(&self.all);
        if all.no == building.1 .0 {
            all.kept.push((path.to_string(), made.clone()));
            let over = all.kept.len().saturating_sub(KEPT);
            all.kept.drain(..over);
        }
        drop(all);
        Ok(made)
    }
}

/// A model being built; no longer so when dropped, after a panic too.
struct Building<'a, T>(&'a Previews<T>, (u64, String));

impl<T> Drop for Building<'_, T> {
    fn drop(&mut self) {
        held(&self.0.all).building.remove(&self.1);
        self.0.built.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::mpsc::channel;

    fn number(p: &Previews<u32>, path: &str, n: u32) -> u32 {
        *p.once(path, || Ok(Arc::new(n))).unwrap()
    }

    #[test]
    fn two_asks_at_once_build_one() {
        let (p, builds) = (Previews::default(), AtomicUsize::new(0));
        let build = || {
            builds.fetch_add(1, SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok(Arc::new(7))
        };
        std::thread::scope(|s| {
            let asks: Vec<_> = (0..4).map(|_| s.spawn(|| *p.once("a", build).unwrap())).collect();
            assert!(asks.into_iter().all(|a| a.join().unwrap() == 7));
        });
        assert_eq!(builds.load(SeqCst), 1);
    }

    #[test]
    fn a_model_built_from_old_files_is_not_kept() {
        let p = Previews::default();
        let (started, start) = channel();
        let (go, wait) = channel::<()>();
        std::thread::scope(|s| {
            let q = &p;
            let old = s.spawn(move || {
                let build = || {
                    started.send(()).unwrap();
                    wait.recv().unwrap();
                    Ok(Arc::new(1))
                };
                *q.once("a", build).unwrap()
            });
            start.recv().unwrap();
            p.clear();
            // Nobody waits for the old one after the change.
            assert_eq!(number(&p, "a", 2), 2);
            go.send(()).unwrap();
            assert_eq!(old.join().unwrap(), 1);
        });
        assert_eq!(p.get("a").as_deref(), Some(&2));
    }

    #[test]
    fn a_build_that_fails_or_panics_lets_the_next_one_in() {
        let p = Previews::default();
        assert_eq!(p.once("a", || Err("no".to_string())).unwrap_err(), "no");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.once("a", || panic!("a broken file"))));
        assert!(r.is_err());
        assert_eq!(number(&p, "a", 3), 3);
    }

    #[test]
    fn the_ones_asked_for_last_are_kept() {
        let p = Previews::default();
        for (i, path) in ["a", "b", "c", "d"].iter().enumerate() {
            number(&p, path, i as u32);
        }
        assert!(p.get("a").is_some());
        number(&p, "e", 4);
        assert!(p.get("b").is_none() && p.get("a").is_some() && p.get("e").is_some());
    }
}
