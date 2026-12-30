//! The edits of an opened mod. [`View`] is one view of a path's bytes, the edits over the opened
//! mod over the game; edits apply in [`Kind`] order, the order a pack writes them, so on one path
//! a later kind wins. [`Shared`] lets snapshots of the edits share their maps, [`History`] keeps
//! undo and redo over them, [`BlobStore`] keeps saved bytes on disk under their hash,
//! [`write_pack`] writes a pack, [`unpack`](fn@unpack) takes files out, and [`search`] and [`list_dir`] look through them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use s2_vpk::{Layers, VpkError};

mod blobs;
mod history;
mod listing;
mod pack;
mod scratch;
mod shared;
mod unpack;

pub use blobs::BlobStore;
pub use history::{History, LEVELS};
pub use listing::{list_dir, overview, search, search_either, DirResult, EntryInfo, FolderRow, KindStat, LayerInfo, SearchResult, VpkOverview};
pub use pack::{fits, game_path, mod_files, mod_fits, mod_size, write_pack, write_pack_watched, PackError, PackFile};
pub use scratch::{left_behind, sweep, Scratch};
pub use shared::Shared;
pub use unpack::{unpack, UnpackError};

/// File bytes, shared: a clone copies a pointer, not the bytes.
pub type Blob = bytes::Bytes;

/// Path -> bytes, for one kind of edit.
pub type Files = BTreeMap<String, Blob>;

/// What kind of edit made a file, in the order a pack applies them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Voice,
    Particle,
    ModelSwap,
    /// Textures, hero titles and name files.
    Texture,
    Graph,
    /// Clips, placed copies and the menu camera repair.
    Clip,
    Physics,
    /// The game's scripts.
    Script,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Voice, Kind::Particle, Kind::ModelSwap, Kind::Texture, Kind::Graph, Kind::Clip, Kind::Physics, Kind::Script];

    fn at(self) -> usize {
        self as usize
    }
}

/// The opened mod over the game, with the edits of each kind on top.
#[derive(Clone)]
pub struct View {
    layers: Arc<Layers>,
    edits: [Files; Kind::ALL.len()],
}

impl View {
    /// No edits: the mod over the game.
    pub fn new(layers: Arc<Layers>) -> Self {
        View { layers, edits: Default::default() }
    }

    /// Adds files made by `kind`; a path given twice keeps the later bytes.
    pub fn with(mut self, kind: Kind, files: impl IntoIterator<Item = (String, Blob)>) -> Self {
        self.edits[kind.at()].extend(files);
        self
    }

    pub fn layers(&self) -> &Arc<Layers> {
        &self.layers
    }

    /// The bytes as packed: the last kind that changed `path`, else the mod's, else the game's.
    pub fn current(&self, path: &str) -> Result<Blob, VpkError> {
        self.through(Kind::ALL.len(), path)
    }

    /// What an edit of `kind` starts from: the kinds before it.
    pub fn below(&self, kind: Kind, path: &str) -> Result<Blob, VpkError> {
        self.through(kind.at(), path)
    }

    /// As [`View::below`], with the edit of `kind` itself on top (for edits that stack).
    pub fn upto(&self, kind: Kind, path: &str) -> Result<Blob, VpkError> {
        self.through(kind.at() + 1, path)
    }

    /// The mod's file, else the game's.
    pub fn original(&self, path: &str) -> Result<Blob, VpkError> {
        self.layers.read(path).map(Blob::from)
    }

    /// The game's own file; the mod's when the game has none.
    pub fn game(&self, path: &str) -> Result<Blob, VpkError> {
        match self.layers.base().and_then(|b| b.get(path).map(|e| (b, e))) {
            Some((base, e)) => base.read(e).map(Blob::from),
            None => self.original(path),
        }
    }

    /// The file an edit of `kind` made, if one did.
    pub fn edit(&self, kind: Kind, path: &str) -> Option<&Blob> {
        self.edits[kind.at()].get(path)
    }

    pub fn is_edited(&self, path: &str) -> bool {
        self.edits.iter().any(|f| f.contains_key(path))
    }

    /// Whether an edit made a file whose path starts with `prefix`.
    pub fn edited_under(&self, prefix: &str) -> bool {
        self.edits.iter().any(|f| f.keys().any(|k| k.starts_with(prefix)))
    }

    /// Every edited file as packed: a later kind wins.
    pub fn edits(&self) -> Files {
        let mut out = Files::new();
        for f in &self.edits {
            out.extend(f.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        out
    }

    /// An edit made it, or the mod or the game has it.
    pub fn contains(&self, path: &str) -> bool {
        self.is_edited(path) || self.layers.contains(path)
    }

    /// Files directly in `dir` whose name ends with `suffix`: the archives', then those only edits make.
    pub fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
        let listing = self.layers.read_dir(dir);
        let mut out: Vec<String> = listing.files.iter().filter(|(_, e)| e.path().ends_with(suffix)).map(|(_, e)| e.path().to_owned()).collect();
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let made: BTreeSet<&String> = self.edits.iter().flat_map(|f| f.keys()).collect();
        for k in made {
            if k.ends_with(suffix) && k.strip_prefix(&prefix).is_some_and(|r| !r.contains('/')) && !out.contains(k) {
                out.push(k.clone());
            }
        }
        out
    }

    fn through(&self, end: usize, path: &str) -> Result<Blob, VpkError> {
        match self.edits[..end].iter().rev().find_map(|f| f.get(path)) {
            Some(b) => Ok(b.clone()),
            None => self.original(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) struct Dir(pub(crate) std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // A game with `a`, `b`, `m/c` and a mod with its own `b` and `m/d`.
    pub(crate) fn layers(name: &str) -> (Dir, Arc<Layers>) {
        let d = Dir(std::env::temp_dir().join(format!("dl_workspace_{name}_{}", std::process::id())));
        std::fs::create_dir_all(&d.0).unwrap();
        let (game, top) = (d.0.join("pak01_dir.vpk"), d.0.join("mod_dir.vpk"));
        let files = |f: &[(&str, &[u8])]| f.iter().map(|(p, b)| ((*p).to_string(), b.to_vec())).collect::<Vec<_>>();
        s2_vpk::write_vpk(&game, &files(&[("a.txt", b"game a"), ("b.txt", b"game b"), ("m/c.txt", b"game c")])).unwrap();
        s2_vpk::write_vpk(&top, &files(&[("b.txt", b"mod b"), ("m/d.txt", b"mod d")])).unwrap();
        let l = Layers::new(s2_vpk::VpkArchive::open(&top).unwrap(), Some(s2_vpk::VpkArchive::open(&game).unwrap()));
        (d, Arc::new(l))
    }

    fn one(path: &str, bytes: &'static [u8]) -> [(String, Blob); 1] {
        [(path.to_string(), Blob::from_static(bytes))]
    }

    #[test]
    fn a_later_kind_wins_and_the_mod_beats_the_game() {
        let (_d, l) = layers("order");
        let v =
            View::new(l).with(Kind::Physics, one("b.txt", b"physics")).with(Kind::ModelSwap, one("b.txt", b"swap")).with(Kind::Voice, one("a.txt", b"voice"));
        assert_eq!(v.current("b.txt").unwrap(), "physics");
        assert_eq!(v.current("a.txt").unwrap(), "voice");
        assert_eq!(v.current("m/c.txt").unwrap(), "game c");
        assert_eq!(v.original("b.txt").unwrap(), "mod b");
        assert_eq!(v.game("b.txt").unwrap(), "game b");
        assert_eq!(v.game("m/d.txt").unwrap(), "mod d");
        assert!(v.current("none.txt").is_err());
    }

    #[test]
    fn below_leaves_out_its_own_kind_and_upto_keeps_it() {
        let (_d, l) = layers("below");
        let v = View::new(l).with(Kind::ModelSwap, one("b.txt", b"swap")).with(Kind::Texture, one("b.txt", b"texture")).with(Kind::Clip, one("b.txt", b"clip"));
        assert_eq!(v.below(Kind::Texture, "b.txt").unwrap(), "swap");
        assert_eq!(v.upto(Kind::Texture, "b.txt").unwrap(), "texture");
        assert_eq!(v.below(Kind::Physics, "b.txt").unwrap(), "clip");
        assert_eq!(v.upto(Kind::ModelSwap, "b.txt").unwrap(), "swap");
        assert_eq!(v.below(Kind::Voice, "b.txt").unwrap(), "mod b");
        assert_eq!(v.edit(Kind::Texture, "b.txt").unwrap(), "texture");
        assert!(v.edit(Kind::Graph, "b.txt").is_none());
    }

    #[test]
    fn edits_merge_in_kind_order_and_a_later_file_of_one_kind_wins() {
        let (_d, l) = layers("merge");
        let v = View::new(l)
            .with(Kind::Clip, one("x.txt", b"clip"))
            .with(Kind::Voice, one("x.txt", b"voice"))
            .with(Kind::ModelSwap, one("m/new.txt", b"first"))
            .with(Kind::ModelSwap, one("m/new.txt", b"second"));
        let all = v.edits();
        assert_eq!(all.keys().collect::<Vec<_>>(), ["m/new.txt", "x.txt"]);
        assert_eq!((&all["x.txt"], &all["m/new.txt"]), (&Blob::from_static(b"clip"), &Blob::from_static(b"second")));
        assert!(v.is_edited("x.txt") && !v.is_edited("a.txt"));
        assert!(v.edited_under("m/") && !v.edited_under("q/"));
        assert!(v.contains("m/new.txt") && v.contains("a.txt") && !v.contains("q.txt"));
    }

    #[test]
    fn listing_adds_files_only_edits_make() {
        let (_d, l) = layers("list");
        let v =
            View::new(l).with(Kind::Clip, one("m/z.txt", b"z")).with(Kind::Texture, one("m/c.txt", b"edited c")).with(Kind::Voice, one("m/deep/y.txt", b"y"));
        assert_eq!(v.list_files("m", ".txt"), ["m/c.txt", "m/d.txt", "m/z.txt"]);
        assert_eq!(v.list_files("m/", ".bin"), Vec::<String>::new());
    }

    #[test]
    fn a_clone_shares_the_bytes() {
        let (_d, l) = layers("share");
        let big = Blob::from(vec![7u8; 1 << 20]);
        let v = View::new(l).with(Kind::ModelSwap, [("big.bin".to_string(), big.clone())]);
        let w = v.clone();
        assert_eq!(w.current("big.bin").unwrap().as_ptr(), big.as_ptr());
    }

    #[test]
    fn kinds_stand_in_their_order() {
        assert!(Kind::ALL.iter().enumerate().all(|(i, k)| k.at() == i));
    }

    #[test]
    fn voice_comes_first_and_game_ignores_edits() {
        let (_d, l) = layers("voice");
        let v = View::new(l).with(Kind::Voice, one("b.txt", b"voice")).with(Kind::Texture, one("m/d.txt", b"edited d"));
        assert_eq!(v.below(Kind::Voice, "b.txt").unwrap(), "mod b");
        assert_eq!(v.upto(Kind::Voice, "b.txt").unwrap(), "voice");
        assert_eq!(v.below(Kind::Particle, "b.txt").unwrap(), "voice");
        assert_eq!(v.game("m/d.txt").unwrap(), "mod d");
        assert!(v.game("none.txt").is_err());
    }
}
