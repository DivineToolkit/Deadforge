//! The Panorama images there are: the icons and HUD pictures a mod can replace.

use std::collections::BTreeSet;

use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageEntry {
    pub path: String,
    pub size: u64,
    /// `mod` when the opened VPK has it.
    pub origin: String,
    pub edited: bool,
}

/// Images (`.vtex_c`) under `prefix` in the opened VPK and the game, by path.
pub fn images(layers: &Layers, prefix: &str, edited: impl Fn(&str) -> bool) -> Vec<ImageEntry> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut add = |v: &VpkArchive, origin: &str| {
        for e in v.entries() {
            let path = e.path();
            if path.starts_with(prefix) && path.ends_with(".vtex_c") && seen.insert(path.to_owned()) {
                out.push(ImageEntry { path: path.to_owned(), size: e.size(), origin: origin.into(), edited: edited(path) });
            }
        }
    };
    add(layers.top(), if layers.opened_game() { "game" } else { "mod" });
    if let Some(b) = layers.base() {
        add(b, "game");
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mods_image_stands_for_the_games() {
        let dir = std::env::temp_dir().join(format!("dl-images-list-{}", std::process::id()));
        let game = dir.join("game").join("citadel");
        std::fs::create_dir_all(&game).unwrap();
        let file = |p: &str, n: usize| (p.to_string(), vec![1u8; n]);
        let (own, pak) = (dir.join("own_dir.vpk"), game.join("pak01_dir.vpk"));
        s2_vpk::write_vpk(&own, &[file("panorama/images/b.vtex_c", 2), file("panorama/images/b.txt", 1), file("m/b.vtex_c", 1)]).unwrap();
        s2_vpk::write_vpk(&pak, &[file("panorama/images/b.vtex_c", 5), file("panorama/images/a.vtex_c", 3)]).unwrap();
        let open = |p| VpkArchive::open(p).unwrap();
        let short = |l: &Layers| {
            let all = images(l, "panorama/", |p| p.ends_with("a.vtex_c")).into_iter();
            all.map(|e| (e.path, e.size, e.origin, e.edited)).collect::<Vec<_>>()
        };
        let modded = short(&Layers::new(open(&own), Some(open(&pak))));
        let game = short(&Layers::new(open(&pak), None));
        std::fs::remove_dir_all(&dir).unwrap();
        let row = |p: &str, n, o: &str, e| (format!("panorama/images/{p}.vtex_c"), n, o.to_string(), e);
        assert_eq!(modded, [row("a", 3, "game", true), row("b", 2, "mod", false)]);
        assert_eq!(game, [row("a", 3, "game", true), row("b", 5, "game", false)]);
    }
}
