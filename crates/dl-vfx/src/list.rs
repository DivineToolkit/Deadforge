//! Which effects the opened VPK has, whose they are, and how many colours are in them.

use s2_vpk::{Layers, Origin, VpkArchive, VpkEntry};
use serde::Serialize;

use crate::owner::Owners;
use crate::scan_vpcf;

/// Among the chosen heroes: every effect of the game.
const EVERY_EFFECT: &str = "*";

#[derive(Debug, Serialize)]
pub struct VfxFile {
    pub path: String,
    pub size: u64,
    /// `mod` (in the opened VPK) or `game` (only the game VPK has it).
    pub origin: String,
    /// The hero listed that this particle belongs to.
    pub hero: Option<String>,
    /// Colors found. Only counted for the opened VPK's own files; `None` for game files.
    pub colors: Option<usize>,
    pub error: Option<String>,
    /// Neither the game nor the mod has it: a copy, or one whose file is gone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only_edit: bool,
}

impl VfxFile {
    /// An effect that only an edit holds, of one of `heroes`: `read` is its file.
    pub fn of_edit(path: &str, owners: &Owners, read: Result<Vec<u8>, String>, heroes: &[String]) -> VfxFile {
        let size = read.as_ref().map_or(0, |b| b.len() as u64);
        let (colors, error) = colors_in(read);
        VfxFile { path: path.to_owned(), size, origin: Origin::Mod.as_str().into(), hero: owners.among(path, heroes), colors, error, only_edit: true }
    }
}

fn colors_in(read: Result<Vec<u8>, String>) -> (Option<usize>, Option<String>) {
    match read.and_then(|b| Ok(scan_vpcf(&b)?)) {
        Ok(slots) => (Some(slots.len()), None),
        Err(e) => (None, Some(e)),
    }
}

/// The opened VPK, with what in it is the creator's own told from what is the game's.
pub struct Opened<'a> {
    layers: &'a Layers,
    /// The VPK is the game's own pak, or `copy_of` it.
    direct: bool,
    copy_of: Option<&'a VpkArchive>,
}

impl<'a> Opened<'a> {
    pub fn new(layers: &'a Layers) -> Opened<'a> {
        let direct = layers.opened_game();
        // A mod holding nearly as much as the game is a copy of its pak: only what differs in it is the creator's.
        let copy_of = layers.base().filter(|b| !direct && layers.top().entries().len() * 10 >= b.entries().len() * 9);
        Opened { layers, direct, copy_of }
    }

    /// The opened VPK is the game itself.
    pub fn whole_game(&self) -> bool {
        self.direct || self.copy_of.is_some()
    }

    fn as_game(&self, e: &VpkEntry<'_>) -> bool {
        self.direct || self.copy_of.is_some_and(|b| b.get(e.path()).is_some_and(|g| (g.size(), g.crc()) == (e.size(), e.crc())))
    }

    /// The creator's own files, of every type.
    pub fn own_paths(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.layers.top().entries().iter().filter(|e| !self.as_game(e)).map(|e| e.path())
    }

    /// The heroes to list effects of: those `asked` for that there are, else the `detected` ones.
    pub fn heroes(&self, asked: Option<Vec<String>>, detected: &[String], known: &[String]) -> Vec<String> {
        match asked {
            Some(h) => h.into_iter().filter(|x| known.contains(x) || (self.whole_game() && x == EVERY_EFFECT)).collect(),
            None => detected.to_vec(),
        }
    }

    /// The creator's effects with their colours counted; of the game's only names, those of `heroes`, when asked for.
    pub fn effects(&self, heroes: &[String], owners: &Owners, include_game: bool) -> Vec<VfxFile> {
        let every = self.whole_game() && heroes.iter().any(|h| h == EVERY_EFFECT);
        let games = include_game || self.whole_game();
        let row = |(origin, e): (Origin, VpkEntry<'_>)| {
            let mine = matches!(origin, Origin::Mod) && !self.as_game(&e);
            let hero = owners.among(e.path(), heroes);
            if !mine && !(games && hero.is_some() && !owners.is_internal(e.path())) && !every {
                return None;
            }
            let (colors, error) = if mine { colors_in(self.layers.read(e.path()).map_err(|x| x.to_string())) } else { (None, None) };
            let origin = if mine { Origin::Mod } else { Origin::Game };
            Some(VfxFile { path: e.path().to_owned(), size: e.size(), origin: origin.as_str().into(), hero, colors, error, only_edit: false })
        };
        self.layers.search(".vpcf_c").filter(|(_, e)| e.path().ends_with(".vpcf_c")).filter_map(row).collect()
    }
}
