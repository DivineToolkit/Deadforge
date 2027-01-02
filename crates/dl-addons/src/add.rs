//! Putting a mod into addons, and taking one out.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use s2_vpk::VpkArchive;

use crate::files::{changed, content_of, cut_off, files_in, name_of, pak_files};
use crate::switch::move_all;
use crate::torn::{missing_parts, parts_beside};
use crate::{is_pak_name, moves, Addons, AddonsError, DISABLED};

/// A mod that [`Addons::add`] put into addons.
#[derive(Debug)]
pub struct Put {
    /// Its library id.
    pub id: String,
    /// How many of its files are not what their checksum says. The game does not look at those, so it may work all the same.
    pub changed: usize,
    /// Copies of this mod that are not whole, by library id: this one can take their place.
    pub broken: Vec<String>,
}

/// Why the file at `from` is not taken for a mod, for the creator.
fn no_vpk(from: &Path, e: &impl std::fmt::Display) -> String {
    let mut start = Vec::new();
    match std::fs::File::open(from).and_then(|f| f.take(4).read_to_end(&mut start)) {
        Ok(0) => "The file is empty.".into(),
        Ok(_) if start != [0x34, 0x12, 0xaa, 0x55] => "It is no VPK file, it only has the name of one.".into(),
        Ok(_) => format!("It is cut off or damaged, so it does not open ({e}). Download it again."),
        Err(_) => format!("It does not open: {e}."),
    }
}

impl Addons<'_> {
    /// Copies the mod at `from`, whatever its name, into addons under the first number nothing there has, with its
    /// numbered parts. The game sees it only once all of it is there.
    pub fn add(&self, from: &Path) -> Result<Put, AddonsError> {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = name_of(from);
        let refused = |why: String| AddonsError::Refused(format!("{name} was not added. {why}"));
        let (parts, content, changed) = {
            let v = VpkArchive::open(from).map_err(|e| refused(no_vpk(from, &e)))?;
            if v.entries().is_empty() {
                return Err(refused("There is nothing in it.".into()));
            }
            let gone = missing_parts(&v, from, false);
            if !gone.is_empty() {
                return Err(refused(format!("It comes in several files, and these are not beside it or damaged: {}.", gone.join(", "))));
            }
            if cut_off(&v, from) {
                return Err(refused("The end of the file is missing. Download it again.".into()));
            }
            (parts_beside(&v, from), content_of(&v), changed(&v))
        };
        let [on, off] = self.folders();
        let mut broken = Vec::new();
        for (dir, before) in [(&on, String::new()), (&off, format!("{DISABLED}/"))] {
            for p in files_in(dir).into_iter().filter(|p| is_pak_name(&name_of(p))) {
                match VpkArchive::open(&p) {
                    Ok(v) if content_of(&v) != content => {}
                    Ok(v) if cut_off(&v, &p) || (!missing_parts(&v, &p, false).is_empty() && self.look(&p).is_none()) => {
                        broken.push(format!("{before}{}", name_of(&p)))
                    }
                    Ok(_) => return Err(refused(format!("It is in your library already, as {}.", name_of(&p)))),
                    Err(_) => {}
                }
            }
        }
        let mut files: Vec<(PathBuf, String)> = parts.into_iter().map(|(n, p)| (p, format!("_{n:03}.vpk"))).collect();
        // Its list goes last: without it the parts mean nothing to the game.
        files.push((from.to_path_buf(), "_dir.vpk".to_string()));
        std::fs::create_dir_all(&on).map_err(|e| AddonsError::Folder(on.clone(), e))?;
        let free = |n: &String| pak_files(&on, n).is_empty() && pak_files(&off, n).is_empty();
        let num = (1..=99).map(|n| format!("{n:02}")).find(free).ok_or(AddonsError::Full)?;
        let new = format!(".adding-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let moved: Vec<(PathBuf, PathBuf)> =
            files.iter().enumerate().map(|(i, (_, end))| (on.join(format!("{new}-{i}")), on.join(format!("pak{num}{end}")))).collect();
        let copied = files.iter().zip(&moved).try_for_each(|((f, _), (tmp, _))| std::fs::copy(f, tmp).map(drop));
        let done = match copied {
            Ok(()) => move_all(&moved, self.notes, || format!("{name} was not added")),
            Err(e) => Err(refused(format!("Its files could not be copied: {e}."))),
        };
        if done.is_err() {
            for (tmp, _) in &moved {
                let _ = std::fs::remove_file(tmp);
            }
        }
        done.map(|()| Put { id: format!("pak{num}_dir.vpk"), changed, broken })
    }

    /// Takes the mod with this library id out of addons: its files go to the Recycle Bin.
    pub fn remove(&self, id: &str) -> Result<(), AddonsError> {
        let files = self.own_files(id, "removed")?;
        moves::recycle(&files).map_err(|e| AddonsError::Refused(format!("{id} was not removed: {e}.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl crate::Notes for Nothing {
        fn under(&self, _: &Path) -> Vec<PathBuf> {
            vec![]
        }
    }

    #[test]
    fn a_mod_goes_in_under_a_free_number_and_only_once() {
        let d = std::env::temp_dir().join(format!("df-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (addons, dl) = (d.join("addons"), d.join("dl"));
        std::fs::create_dir_all(addons.join(crate::DISABLED)).unwrap();
        std::fs::create_dir_all(&dl).unwrap();
        let make = |p: PathBuf, text: &str| s2_vpk::write_vpk(&p, &[("a.txt".to_string(), text.as_bytes().to_vec())]).unwrap();
        make(addons.join("pak01_dir.vpk"), "one");
        make(addons.join(crate::DISABLED).join("pak02_dir.vpk"), "two");
        make(dl.join("Cool hat.vpk"), "three");
        make(dl.join("same_dir.vpk"), "two");
        std::fs::write(dl.join("junk.vpk"), "junk").unwrap();
        let of = Addons::new(&addons, &Nothing);
        let put = of.add(&dl.join("Cool hat.vpk")).unwrap();
        assert_eq!((put.id.as_str(), put.changed, put.broken.len()), ("pak03_dir.vpk", 0, 0));
        assert!(dl.join("Cool hat.vpk").is_file(), "it is copied");
        let why = |n: &str| of.add(&dl.join(n)).unwrap_err().to_string();
        assert!(why("Cool hat.vpk").ends_with("in your library already, as pak03_dir.vpk."));
        assert!(why("same_dir.vpk").ends_with("as pak02_dir.vpk."));
        assert_eq!(why("junk.vpk"), "junk.vpk was not added. It is no VPK file, it only has the name of one.");
        let left: Vec<String> = files_in(&addons).iter().map(|p| name_of(p)).filter(|n| n.starts_with('.')).collect();
        assert!(left.is_empty(), "{left:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Found by a download that broke off: it went in as on, and the whole file was then refused as there already.
    #[test]
    fn a_mod_that_is_cut_off_stays_out_and_the_whole_one_takes_its_place() {
        let d = std::env::temp_dir().join(format!("df-add-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (addons, dl) = (d.join("addons"), d.join("dl"));
        std::fs::create_dir_all(addons.join(crate::DISABLED)).unwrap();
        std::fs::create_dir_all(&dl).unwrap();
        let whole = dl.join("Hat.vpk");
        s2_vpk::write_vpk(&whole, &[("a.txt".to_string(), vec![1; 5000]), ("b.txt".to_string(), vec![2; 5000])]).unwrap();
        let bytes = std::fs::read(&whole).unwrap();
        let cut = &bytes[..bytes.len() - 4000];
        std::fs::write(dl.join("cut.vpk"), cut).unwrap();
        std::fs::write(dl.join("empty.vpk"), "").unwrap();
        std::fs::write(dl.join("start.vpk"), &bytes[..20]).unwrap();
        let of = Addons::new(&addons, &Nothing);
        let why = |n: &str| of.add(&dl.join(n)).unwrap_err().to_string();
        assert_eq!(why("cut.vpk"), "cut.vpk was not added. The end of the file is missing. Download it again.");
        assert_eq!(why("empty.vpk"), "empty.vpk was not added. The file is empty.");
        assert!(why("start.vpk").starts_with("start.vpk was not added. It is cut off or damaged"), "{}", why("start.vpk"));
        // Two came in before this was looked at.
        std::fs::write(addons.join("pak01_dir.vpk"), cut).unwrap();
        std::fs::write(addons.join(crate::DISABLED).join("pak02_dir.vpk"), cut).unwrap();
        let put = of.add(&whole).unwrap();
        assert_eq!((put.id.as_str(), put.changed), ("pak03_dir.vpk", 0));
        assert_eq!(put.broken, ["pak01_dir.vpk", "_disabled/pak02_dir.vpk"]);
        assert_eq!(std::fs::read(addons.join("pak03_dir.vpk")).unwrap(), bytes);
        // One whose data was written over is as long as it should be.
        let mut other = bytes.clone();
        let at = other.len() - 3000;
        other[at] ^= 0xff;
        for id in ["pak01_dir.vpk", "_disabled/pak02_dir.vpk", "pak03_dir.vpk"] {
            std::fs::remove_file(addons.join(id)).unwrap();
        }
        std::fs::write(dl.join("odd.vpk"), other).unwrap();
        assert_eq!(of.add(&dl.join("odd.vpk")).unwrap().changed, 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
