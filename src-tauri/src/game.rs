//! The game's archive, opened once: the opened mod, the extractor, the cache on disk and the Effects page share it.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime};

use s2_vpk::{Layers, VpkArchive, VpkError};

use super::held;

/// Which file it is, its size and when it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    id: (u32, u64),
    size: u64,
    changed: SystemTime,
}

pub type Signature = Vec<Mark>;

type Stamp = (PathBuf, Signature);

/// Two changes closer than this may carry the same time: a clock tick, or two seconds on some drives.
const TICK: Duration = Duration::from_secs(2);

/// The volume of an open file and its number there: a file put in the place of another has its own.
#[cfg(windows)]
fn id_of(f: &File) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        id: [u32; 2],
    }
    extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut Info) -> i32;
    }
    let mut i = Info::default();
    let read = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut i) } != 0;
    read.then(|| (i.volume, u64::from(i.id[0]) << 32 | u64::from(i.id[1])))
}

#[cfg(windows)]
pub fn mark(p: &Path) -> Option<Mark> {
    use std::os::windows::fs::OpenOptionsExt;
    // Asks for no access, so it is in nobody's way.
    let f = File::options().access_mode(0).open(p).ok()?;
    let m = f.metadata().ok()?;
    Some(Mark { id: id_of(&f)?, size: m.len(), changed: m.modified().ok()? })
}

/// The files of a VPK set (the dir file and its numbered archives) as they are now.
pub fn vpk_signature(dir: &Path) -> Option<Signature> {
    let mut out = vec![mark(dir)?];
    if let Some(stem) = dir.file_name()?.to_string_lossy().strip_suffix("_dir.vpk") {
        out.extend((0..1000).map_while(|i| mark(&dir.with_file_name(format!("{stem}_{i:03}.vpk")))));
    }
    Some(out)
}

/// The archive and its numbered files as they are now: after an update of the game old places hold something else.
/// `None` when one was changed so lately that a further change could look the same.
fn stamp(path: &Path, files: Option<Signature>) -> Option<Stamp> {
    let files = files?;
    settled(&files, SystemTime::now()).then(|| (path.to_path_buf(), files))
}

fn settled(files: &Signature, now: SystemTime) -> bool {
    // A time ahead of the clock is as good as any other once it is far enough.
    files.iter().all(|f| now.duration_since(f.changed).unwrap_or_else(|ahead| ahead.duration()) > TICK)
}

#[derive(Default)]
pub struct Game {
    kept: Mutex<Option<(Stamp, Arc<Layers>)>>,
    /// How the files of each archive still in use were when it was read.
    read: Mutex<Vec<(Weak<VpkArchive>, Signature)>>,
    /// Where the installed game was found.
    found: Mutex<Option<PathBuf>>,
}

impl Game {
    /// The archive at `path` with nothing over it. Whoever asks meanwhile waits, so it is not opened twice.
    pub fn alone(&self, path: &Path) -> Result<Arc<Layers>, VpkError> {
        let mut kept = held(&self.kept);
        let files = vpk_signature(path);
        let now = stamp(path, files.clone());
        if let Some((_, l)) = kept.as_ref().filter(|(s, _)| Some(s) == now.as_ref()) {
            return Ok(l.clone());
        }
        let l = self.read(path, files)?;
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

    fn read(&self, path: &Path, files: Option<Signature>) -> Result<Arc<Layers>, VpkError> {
        let l = Arc::new(Layers::new(VpkArchive::open(path)?, None));
        let mut read = held(&self.read);
        read.retain(|(a, _)| a.strong_count() > 0);
        read.extend(files.map(|f| (Arc::downgrade(l.top_arc()), f)));
        Ok(l)
    }

    /// How the files of `archive` were just before it was read.
    pub fn as_read(&self, archive: &Arc<VpkArchive>) -> Option<Signature> {
        held(&self.read).iter().find(|(a, _)| a.as_ptr() == Arc::as_ptr(archive)).map(|(_, f)| f.clone())
    }

    /// The archive a creator opens: shared when it is the game itself, a mod never takes the game's place here.
    pub fn opened(&self, path: &Path) -> Result<Arc<VpkArchive>, VpkError> {
        let files = vpk_signature(path);
        let now = stamp(path, files.clone());
        if let Some((_, l)) = held(&self.kept).as_ref().filter(|(s, _)| Some(s) == now.as_ref()) {
            return Ok(l.top_arc().clone());
        }
        let l = self.read(path, files)?;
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

    /// As if it was written long ago.
    fn age(p: &Path) {
        File::options().write(true).open(p).unwrap().set_modified(long_ago()).unwrap();
    }

    fn long_ago() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    #[test]
    fn the_game_is_opened_once_until_it_changes() {
        let d = std::env::temp_dir().join(format!("df-game-{}", std::process::id()));
        let dir = d.join("game").join("citadel");
        std::fs::create_dir_all(dir.join("addons")).unwrap();
        let (pak, addon) = (dir.join("pak01_dir.vpk"), dir.join("addons").join("pak01_dir.vpk"));
        let write = |p: &Path, text: &[u8]| {
            s2_vpk::write_vpk(p, &[("a.txt".to_string(), text.to_vec())]).unwrap();
            age(p);
        };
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

    #[test]
    fn a_numbered_file_replaced_after_its_list_is_noticed() {
        let d = std::env::temp_dir().join(format!("df-game-parts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (pak, part) = (d.join("pak01_dir.vpk"), d.join("pak01_000.vpk"));
        // An update half done: the list already names the new bytes, the numbered file has the old ones.
        let mut tree = b"txt\0 \0a\0".to_vec();
        tree.extend(crc32fast::hash(b"new").to_le_bytes());
        tree.extend([0; 8]);
        tree.extend([3, 0, 0, 0, 0xff, 0xff, 0, 0, 0]);
        let mut dir = [0x55aa_1234u32, 1, tree.len() as u32].map(u32::to_le_bytes).concat();
        dir.extend(tree);
        std::fs::write(&pak, dir).unwrap();
        std::fs::write(&part, b"old").unwrap();
        age(&pak);
        age(&part);
        let g = Game::default();
        let early = g.alone(&pak).unwrap();
        assert_eq!(early.read("a.txt").unwrap(), b"old");
        assert!(Arc::ptr_eq(&early, &g.alone(&pak).unwrap()));

        // Of the same size and time as the old one.
        std::fs::write(d.join("fresh"), b"new").unwrap();
        age(&d.join("fresh"));
        std::fs::rename(d.join("fresh"), &part).unwrap();
        assert_eq!(g.alone(&pak).unwrap().read("a.txt").unwrap(), b"new");
        assert_eq!(g.opened(&pak).unwrap().read(g.opened(&pak).unwrap().get("a.txt").unwrap()).unwrap(), b"new");
        drop((early, g));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_changed_just_now_is_not_trusted_to_stay() {
        let at = long_ago();
        let files = |changed| vec![Mark { id: (1, 1), size: 3, changed: at - TICK * 9 }, Mark { id: (1, 2), size: 3, changed }];
        assert!(settled(&files(at - TICK * 2), at) && settled(&files(at + TICK * 2), at));
        assert!(!settled(&files(at), at) && !settled(&files(at - TICK), at) && !settled(&files(at + TICK / 2), at));
    }

    /// Its bytes written over with as many others within one tick.
    #[test]
    fn a_file_still_being_written_is_read_again() {
        let d = std::env::temp_dir().join(format!("df-game-tick-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let pak = d.join("pak01_dir.vpk");
        // Ahead of the clock, so a slow computer is still within the tick.
        let tick = SystemTime::now() + TICK / 2;
        let write = |text: &[u8]| {
            s2_vpk::write_vpk(d.join("next"), &[("a.txt".to_string(), text.to_vec())]).unwrap();
            let f = File::options().create(true).truncate(true).write(true).open(&pak).unwrap();
            std::io::copy(&mut File::open(d.join("next")).unwrap(), &mut &f).unwrap();
            f.set_modified(tick).unwrap();
        };
        write(b"old");
        let before = vpk_signature(&pak);
        let g = Game::default();
        assert_eq!(g.alone(&pak).unwrap().read("a.txt").unwrap(), b"old");
        write(b"new");
        assert!(before == vpk_signature(&pak), "nothing tells them apart");
        assert_eq!(g.alone(&pak).unwrap().read("a.txt").unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&d);
    }
}
