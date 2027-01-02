//! The paks the game loads from addons.

use std::collections::HashSet;
use std::path::Path;

use crate::files::{is_pak_name, pak_files};
use crate::AddonsError;

/// Whether the install around `dir` (its `game/citadel/addons`) mounts it as a `GAME` search path.
pub fn reads_addons(dir: &Path) -> bool {
    let root = dir.parent().and_then(Path::parent).and_then(Path::parent);
    let install = root.and_then(|r| dl_game::GameInstall::at(r).ok());
    install.is_some_and(|g| g.reads_addons(&dl_game::gameinfo::Settings::default()).unwrap_or(false))
}

/// Every name the game loads: `pak01_dir.vpk` to `pak99_dir.vpk`.
pub fn every_pak_name() -> impl Iterator<Item = String> {
    (1..=99).map(|n| format!("pak{n:02}_dir.vpk"))
}

/// The first of them that none of `names` has.
pub fn first_free<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let taken: HashSet<String> = names.into_iter().map(str::to_ascii_lowercase).collect();
    every_pak_name().find(|n| !taken.contains(n))
}

/// The first number, `first` or else 01 to 99, of which none of `dirs` has a file, and that `skip` does not hold back.
pub(crate) fn free_number(dirs: &[&Path], first: Option<&str>, skip: impl Fn(&str) -> bool) -> Option<String> {
    let mut every = first.map(str::to_string).into_iter().chain((1..=99).map(|n| format!("{n:02}")));
    // A part alone takes it too: it may belong to a backup.
    every.find(|n| dirs.iter().all(|d| pak_files(d, n).is_empty()) && !skip(n))
}

/// The paks in `dir` with their sizes, in the order the game searches them: on NTFS the lower number first.
pub fn mounted(dir: &Path) -> Result<Vec<(String, u64)>, AddonsError> {
    let files = std::fs::read_dir(dir).map_err(|e| AddonsError::Folder(dir.into(), e))?;
    let one = |e: std::fs::DirEntry| (e.file_name().to_string_lossy().into_owned(), e.metadata().map_or(0, |m| m.len()));
    let mut paks: Vec<_> = files.flatten().map(one).filter(|(name, _)| is_pak_name(name)).collect();
    paks.sort_by_key(|(name, _)| dl_game::addons::parse_slot(name));
    Ok(paks)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    const GAMEINFO: &str = "\"GameInfo\"\r\n{\r\n\tFileSystem\r\n\t{\r\n\t\tSearchPaths\r\n\t\t{\r\n\t\t\tGame_LowViolence\tcitadel_lv\r\n\t\t\tGame\t\t\t\tCitadel/Addons\r\n\t\t\tGame\t\t\t\tcitadel\r\n\t\t}\r\n\t}\r\n}\r\n";

    /// A fake install with these gameinfo files: does it read its addons folder?
    fn mounts(gameinfo: &str, branch: Option<&str>) -> bool {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("df-gameinfo-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let citadel = root.join("game").join("citadel");
        std::fs::create_dir_all(citadel.join("addons")).unwrap();
        std::fs::write(citadel.join("pak01_dir.vpk"), b"x").unwrap();
        std::fs::write(citadel.join("gameinfo.gi"), gameinfo).unwrap();
        if let Some(b) = branch {
            std::fs::write(citadel.join("gameinfo_branchspecific.gi"), b).unwrap();
        }
        let got = super::reads_addons(&citadel.join("addons"));
        let _ = std::fs::remove_dir_all(&root);
        got
    }

    #[test]
    fn the_addons_path_is_a_game_search_path() {
        assert!(mounts(GAMEINFO, None));
        let off = [
            GAMEINFO.replace("\t\t\tGame\t\t\t\tCitadel/Addons", "\t\t\t// Game\t\t\t\tcitadel/addons"),
            GAMEINFO.replace("Citadel/Addons", "citadel/addons_old"),
            GAMEINFO.replace("Game\t\t\t\tCitadel", "Write\t\t\t\tCitadel"),
            GAMEINFO.replace("\t\tSearchPaths", "\t\t// paths\\\n\t\tSearchPaths"),
        ];
        for gi in off {
            assert!(!mounts(&gi, None), "{gi}");
        }
        assert!(!mounts("\"GameInfo\" {", None));
    }

    #[test]
    fn the_addons_path_is_mounted_as_the_engine_reads_gameinfo() {
        let on = [GAMEINFO.replace("Citadel/Addons", "citadel\\addons"), GAMEINFO.replace("Citadel/Addons", "./citadel//addons/")];
        for gi in on {
            assert!(mounts(&gi, None), "{gi}");
        }
        let off = GAMEINFO.replace("Citadel/Addons", "citadel/addons [$LINUX]");
        assert!(!mounts(&off, None), "{off}");
        let branch = "\"GameInfo\" { FileSystem { SearchPaths { Game citadel } } }";
        assert!(!mounts(GAMEINFO, Some(branch)), "the branch file's search paths replace the main ones");
    }

    #[test]
    fn only_the_paks_the_engine_mounts_are_addons() {
        for good in ["pak01_dir.vpk", "PAK99_DIR.VPK"] {
            assert!(crate::is_pak_name(good), "{good}");
        }
        for bad in ["pak00_dir.vpk", "pak1_dir.vpk", "pak001_dir.vpk", "pak01_000.vpk", "pak0a_dir.vpk"] {
            assert!(!crate::is_pak_name(bad), "{bad}");
        }
    }

    #[test]
    fn paks_are_listed_in_the_order_the_game_searches_them() {
        let dir = std::env::temp_dir().join(format!("df-slots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["pak10_dir.vpk", "PAK05_dir.vpk", "pak04_dir.vpk", "pak04_000.vpk", "pak01_dir.vpk.bak"] {
            std::fs::write(dir.join(n), n).unwrap();
        }
        let paks = super::mounted(&dir).unwrap();
        assert_eq!(paks, ["pak04_dir.vpk", "PAK05_dir.vpk", "pak10_dir.vpk"].map(|n| (n.to_string(), 13)));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(super::mounted(&dir).unwrap_err().to_string().starts_with(&dir.display().to_string()));
    }

    #[test]
    fn a_free_name_is_free_in_any_case_of_letters() {
        assert_eq!(super::first_free(["PAK01_dir.vpk", "pak02_DIR.vpk", "pak04_dir.vpk"]).as_deref(), Some("pak03_dir.vpk"));
        let all: Vec<String> = super::every_pak_name().collect();
        assert_eq!((all.len(), super::first_free(all.iter().map(String::as_str))), (99, None));
    }

    #[test]
    fn a_free_number_has_no_file_in_any_of_the_folders() {
        let dir = std::env::temp_dir().join(format!("df-numbers-{}", std::process::id()));
        let (on, off) = (dir.join("on"), dir.join("off"));
        for (d, n) in [(&on, "pak01_dir.vpk"), (&on, "PAK02_003.vpk"), (&off, "pak03_dir.vpk"), (&on, "pak05_dir.vpk.bak")] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join(n), n).unwrap();
        }
        let both = [on.as_path(), off.as_path()];
        let free = |dirs: &[&std::path::Path], first, skip: &[&str]| super::free_number(dirs, first, |n| skip.contains(&n));
        assert_eq!(free(&both, None, &[]).as_deref(), Some("04"));
        assert_eq!(free(&both, None, &["04"]).as_deref(), Some("05"));
        assert_eq!(free(&both[..1], Some("03"), &[]).as_deref(), Some("03"));
        assert_eq!(free(&both, Some("03"), &[]).as_deref(), Some("04"));
        for n in 1..=99 {
            std::fs::write(off.join(format!("pak{n:02}_000.vpk")), "part").unwrap();
        }
        assert_eq!(free(&both, None, &[]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
