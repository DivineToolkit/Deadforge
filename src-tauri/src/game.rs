//! The game's archive, opened once: the opened mod, the extractor, the cache on disk and the Effects page share it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use s2_vpk::{Layers, VpkArchive, VpkError};

use super::held;

type Stamp = (PathBuf, u64, Option<SystemTime>);

/// The file as it is now: after an update of the game its old places in the pack hold something else.
fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((path.to_path_buf(), m.len(), m.modified().ok()))
}

#[derive(Default)]
pub struct Game {
    kept: Mutex<Option<(Stamp, Arc<Layers>)>>,
    /// Where the installed game was found.
    found: Mutex<Option<PathBuf>>,
}

impl Game {
    /// The archive at `path` with nothing over it. Whoever asks meanwhile waits, so it is not opened twice.
    pub fn alone(&self, path: &Path) -> Result<Arc<Layers>, VpkError> {
        let mut kept = held(&self.kept);
        let now = stamp(path);
        if let Some((_, l)) = kept.as_ref().filter(|(s, _)| Some(s) == now.as_ref()) {
            return Ok(l.clone());
        }
        let l = Arc::new(Layers::new(VpkArchive::open(path)?, None));
        *kept = now.map(|s| (s, l.clone()));
        Ok(l)
    }

    pub fn archive(&self, path: &Path) -> Result<Arc<VpkArchive>, VpkError> {
        self.alone(path).map(|l| l.top_arc().clone())
    }

    /// The game under `layers`, as it is on disk now.
    pub fn under(&self, layers: &Layers) -> Option<Arc<VpkArchive>> {
        self.archive(layers.base()?.dir_path()).ok()
    }

    /// The archive a creator opens: shared when it is the game itself, a mod never takes the game's place here.
    pub fn opened(&self, path: &Path) -> Result<Arc<VpkArchive>, VpkError> {
        let now = stamp(path);
        if let Some((_, l)) = held(&self.kept).as_ref().filter(|(s, _)| Some(s) == now.as_ref()) {
            return Ok(l.top_arc().clone());
        }
        let l = Arc::new(Layers::new(VpkArchive::open(path)?, None));
        if l.opened_game() {
            *held(&self.kept) = now.map(|s| (s, l.clone()));
        }
        Ok(l.top_arc().clone())
    }

    /// The game of this computer.
    pub fn installed(&self) -> Result<Arc<Layers>, String> {
        let mut found = held(&self.found);
        if found.as_ref().is_none_or(|p| !p.is_file()) {
            *found = super::extra::game_pak();
        }
        let path = found.clone().ok_or("Deadlock was not found on this computer. Open a mod or the game's pak01_dir.vpk first.")?;
        drop(found);
        self.alone(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    #[cfg(test)]
    pub fn found_at(&self, path: PathBuf) {
        *held(&self.found) = Some(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_opened_once_until_it_changes() {
        let d = std::env::temp_dir().join(format!("df-game-{}", std::process::id()));
        let dir = d.join("game").join("citadel");
        std::fs::create_dir_all(dir.join("addons")).unwrap();
        let (pak, addon) = (dir.join("pak01_dir.vpk"), dir.join("addons").join("pak01_dir.vpk"));
        let write = |p: &Path, text: &[u8]| s2_vpk::write_vpk(p, &[("a.txt".to_string(), text.to_vec())]).unwrap();
        write(&pak, b"game");
        write(&addon, b"mod");
        let g = Game::default();
        let opened = g.opened(&pak).unwrap();
        g.found_at(pak.clone());
        let l = g.installed().unwrap();
        assert!(Arc::ptr_eq(l.top_arc(), &opened) && Arc::ptr_eq(&l, &g.alone(&pak).unwrap()));
        // A mod is no game, and opening it leaves the game here.
        let m = Layers::shared(g.opened(&addon).unwrap(), Some(g.archive(&pak).unwrap()));
        assert_eq!(m.read("a.txt").unwrap(), b"mod");
        assert!(Arc::ptr_eq(&g.under(&m).unwrap(), &opened));
        // An update of the game: who has the old one keeps it, who asks gets the new one.
        write(&pak, b"the game of today");
        let new = g.under(&m).unwrap();
        assert!(!Arc::ptr_eq(&new, &opened));
        assert_eq!(g.alone(&pak).unwrap().read("a.txt").unwrap(), b"the game of today");
        assert!(g.under(&l).is_none(), "nothing lies under the game");
        drop((opened, l, m, new, g));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
