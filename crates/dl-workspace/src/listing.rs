//! What the opened mod holds, for the page: folders, a search and the totals.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use s2_vpk::{Layers, Origin, VpkArchive, VpkEntry};
use serde::Serialize;

/// The page shows a window of the files and relies on search to narrow them.
const MAX_ROWS: usize = 2000;
/// How many of the biggest files and folders an overview names.
const BIGGEST: usize = 8;

#[derive(Debug, Serialize)]
pub struct EntryInfo {
    pub path: String,
    pub size: u64,
    pub ext: String,
    /// `mod` (in the opened VPK) or `game` (filled in from the game VPK).
    pub origin: String,
}

impl EntryInfo {
    fn new((origin, e): (Origin, VpkEntry<'_>)) -> EntryInfo {
        EntryInfo { path: e.path().to_owned(), size: e.size(), ext: e.extension().to_string(), origin: origin.as_str().to_string() }
    }
}

/// What is stacked: the opened VPK and the game VPK under it.
#[derive(Debug, Serialize)]
pub struct LayerInfo {
    pub mod_path: String,
    pub mod_files: usize,
    pub game_path: Option<String>,
    /// Files only the game VPK has (what gets filled in).
    pub game_files: usize,
}

impl LayerInfo {
    fn of(l: &Layers) -> LayerInfo {
        let (mod_files, game_files) = l.counts();
        let path = |a: &VpkArchive| a.dir_path().display().to_string();
        LayerInfo { mod_path: path(l.top()), mod_files, game_path: l.base().map(path), game_files }
    }
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub total_files: usize,
    /// Files that match, of the asked types.
    pub matches: usize,
    /// How many files of each extension match, whatever types were asked for.
    pub exts: BTreeMap<String, usize>,
    pub rows: Vec<EntryInfo>,
    pub layers: LayerInfo,
}

/// Files whose path holds every word of `query`, of the types `exts`. `game` = the game's own files too, not only the opened mod's.
pub fn search(layers: &Layers, query: &str, exts: Option<&[String]>, game: bool) -> SearchResult {
    search_either(layers, query, &[], exts, game)
}

/// [`search`], with the files that hold every word of one of `also` too. Each file is found and counted once, those of the
/// texts in their order.
pub fn search_either(layers: &Layers, query: &str, also: &[String], exts: Option<&[String]>, game: bool) -> SearchResult {
    let words_of = |query: &str| {
        let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        // The longest word finds the fewest files.
        words.sort_by_key(|w| Reverse(w.len()));
        words
    };
    let texts: Vec<Vec<String>> = std::iter::once(query).chain(also.iter().map(String::as_str).filter(|t| !t.trim().is_empty())).map(words_of).collect();
    let game = game && layers.has_base();
    let mut out = SearchResult { total_files: 0, matches: 0, exts: BTreeMap::new(), rows: Vec::new(), layers: LayerInfo::of(layers) };
    out.total_files = if game { layers.total() } else { layers.top().entries().len() };
    for (n, words) in texts.iter().enumerate() {
        let (first, rest) = words.split_first().map_or(("", &[] as &[String]), |(f, r)| (f.as_str(), r));
        let mut take = |origin: Origin, e: VpkEntry<'_>| {
            if !rest.is_empty() || n > 0 {
                let path = e.path().to_lowercase();
                let holds = |words: &[String]| words.iter().all(|w| path.contains(w));
                // Not what a text before this one found already.
                if !holds(rest) || texts[..n].iter().any(|t| holds(t)) {
                    return;
                }
            }
            let ext = e.extension();
            match out.exts.get_mut(ext) {
                Some(n) => *n += 1,
                None => drop(out.exts.insert(ext.to_string(), 1)),
            }
            if exts.is_some_and(|x| !x.iter().any(|x| x == ext)) {
                return;
            }
            out.matches += 1;
            if out.rows.len() < MAX_ROWS {
                out.rows.push(EntryInfo::new((origin, e)));
            }
        };
        if game {
            layers.search(first).for_each(|(o, e)| take(o, e));
        } else {
            layers.top().search(first).for_each(|e| take(Origin::Mod, e));
        }
    }
    out
}

#[derive(Debug, Serialize)]
pub struct FolderRow {
    pub name: String,
    pub file_count: usize,
}

#[derive(Debug, Serialize)]
pub struct DirResult {
    pub folders: Vec<FolderRow>,
    pub files: Vec<EntryInfo>,
}

/// One folder level of the opened mod; `game` = the game's files in it too.
pub fn list_dir(layers: &Layers, dir: &str, game: bool) -> DirResult {
    let (folders, files) = if game && layers.has_base() {
        let l = layers.read_dir(dir);
        (l.folders, l.files.into_iter().map(EntryInfo::new).collect())
    } else {
        let l = layers.top().read_dir(dir);
        (l.folders, l.files.into_iter().map(|e| EntryInfo::new((Origin::Mod, e))).collect())
    };
    DirResult { folders: folders.into_iter().map(|f| FolderRow { name: f.name, file_count: f.file_count }).collect(), files }
}

#[derive(Debug, Serialize)]
pub struct KindStat {
    pub ext: String,
    pub count: usize,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct VpkOverview {
    pub files: usize,
    pub bytes: u64,
    pub kinds: Vec<KindStat>,
    pub biggest: Vec<(String, u64)>,
    pub folders: Vec<(String, usize, u64)>,
}

/// What an archive holds: file types, biggest files and top folders.
pub fn overview(archive: &VpkArchive) -> VpkOverview {
    let mut kinds: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    let mut folders: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    let mut all: Vec<(&str, u64)> = Vec::new();
    for e in archive.entries() {
        let (path, size) = (e.path(), e.size());
        let kind = path.rsplit_once('.').map_or("", |(_, ext)| ext);
        for sum in [kinds.entry(kind).or_default(), folders.entry(top_folder(path)).or_default()] {
            sum.0 += 1;
            sum.1 += size;
        }
        all.push((path, size));
    }
    let (files, bytes) = (all.len(), all.iter().map(|f| f.1).sum());
    all.sort_by_key(|f| Reverse(f.1));
    all.truncate(BIGGEST);
    let mut kinds: Vec<KindStat> = kinds.into_iter().map(|(ext, (count, bytes))| KindStat { ext: ext.to_string(), count, bytes }).collect();
    kinds.sort_by_key(|k| Reverse(k.bytes));
    let mut folders: Vec<(String, usize, u64)> = folders.into_iter().map(|(k, (count, bytes))| (k.to_string(), count, bytes)).collect();
    folders.sort_by_key(|f| Reverse(f.2));
    folders.truncate(BIGGEST);
    VpkOverview { files, bytes, kinds, biggest: all.into_iter().map(|(p, size)| (p.to_string(), size)).collect(), folders }
}

/// The first two folders of `path`, or what stands before its first `/`.
fn top_folder(path: &str) -> &str {
    let mut cuts = path.match_indices('/').map(|(i, _)| i);
    match (cuts.next(), cuts.next()) {
        (_, Some(second)) => &path[..second],
        (Some(first), None) => &path[..first],
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{layers, Dir};

    fn paths(files: &[EntryInfo]) -> Vec<(&str, &str)> {
        files.iter().map(|f| (f.path.as_str(), f.origin.as_str())).collect()
    }

    #[test]
    fn a_folder_shows_the_mod_alone_or_with_the_game() {
        let (_d, l) = layers("listing_dir");
        let shown = |dir: &str, game: bool| {
            let r = list_dir(&l, dir, game);
            let folders: Vec<_> = r.folders.iter().map(|f| (f.name.clone(), f.file_count)).collect();
            (folders, paths(&r.files).iter().map(|(p, o)| format!("{o} {p}")).collect::<Vec<_>>())
        };
        assert_eq!(shown("", false), (vec![("m".into(), 1)], vec!["mod b.txt".into()]));
        assert_eq!(shown("", true), (vec![("m".into(), 2)], vec!["game a.txt".into(), "mod b.txt".into()]));
        assert_eq!(shown("m", true), (vec![], vec!["game m/c.txt".into(), "mod m/d.txt".into()]));
        assert_eq!(shown("none", true), (vec![], vec![]));
    }

    #[test]
    fn two_texts_count_each_file_once_also_past_the_rows_shown() {
        let d = Dir(std::env::temp_dir().join(format!("dl_workspace_either_{}", std::process::id())));
        std::fs::create_dir_all(&d.0).unwrap();
        let mut files: Vec<(String, Vec<u8>)> = (0..MAX_ROWS + 500).map(|i| (format!("atlas/abrams_{i}.txt"), vec![1])).collect();
        files.extend([("abrams.txt".to_string(), vec![1]), ("atlas/b.bin".to_string(), vec![1])]);
        let path = d.0.join("mod_dir.vpk");
        s2_vpk::write_vpk(&path, &files).unwrap();
        let l = Layers::new(s2_vpk::VpkArchive::open(&path).unwrap(), None);
        let atlas = ["ATLAS".to_string()];
        let found = search_either(&l, "abrams", &atlas, None, false);
        assert_eq!((found.matches, found.rows.len()), (MAX_ROWS + 502, MAX_ROWS));
        assert_eq!((found.exts["txt"], found.exts["bin"]), (MAX_ROWS + 501, 1));
        assert_eq!(search_either(&l, "abrams", &atlas, Some(&["bin".to_string()]), false).matches, 1);
    }

    #[test]
    fn a_heros_new_name_finds_what_the_old_name_and_the_code_find() {
        let d = Dir(std::env::temp_dir().join(format!("dl_workspace_renamed_{}", std::process::id())));
        std::fs::create_dir_all(&d.0).unwrap();
        let files = [
            "models/heroes_wip/abrams/abrams.vmdl_c",
            "models/heroes_wip/abrams/book.vtex_c",
            "sounds/vo/atlas/a.vsnd_c",
            "models/atlas/atlas_model.vmdl_c",
            "models/haze/haze.vmdl_c",
        ];
        let path = d.0.join("mod_dir.vpk");
        s2_vpk::write_vpk(&path, &files.map(|f| (f.to_string(), vec![1]))).unwrap();
        let l = Layers::new(s2_vpk::VpkArchive::open(&path).unwrap(), None);
        // The texts the page sends beside the typed one.
        let count = |typed: &str, also: &[&str]| search_either(&l, typed, &also.iter().map(|t| t.to_string()).collect::<Vec<_>>(), None, false).matches;
        assert_eq!((count("big abe", &["atlas", "abrams", "big_abe", "bigabe"]), count("abrams", &["atlas", "big_abe", "bigabe"])), (4, 4));
        assert_eq!(count("big abe model", &["atlas model", "abrams model"]), count("abrams model", &["atlas model"]));
        assert_eq!(count("heroes_wip/big abe", &["heroes_wip/atlas", "heroes_wip/abrams"]), 2);
        // A blank text would hold every file.
        assert_eq!(count("abrams", &["", " "]), 2);
    }

    #[test]
    fn a_search_counts_every_type_and_lists_the_asked_ones() {
        let (d, l) = layers("listing_search");
        let all = search(&l, "", None, true);
        assert_eq!((all.total_files, all.matches, all.layers.mod_files, all.layers.game_files), (4, 4, 2, 2));
        assert_eq!(all.layers.mod_path, d.0.join("mod_dir.vpk").display().to_string());
        assert_eq!(all.layers.game_path, Some(d.0.join("pak01_dir.vpk").display().to_string()));
        assert_eq!(paths(&search(&l, " TXT  m/ ", None, true).rows), [("m/d.txt", "mod"), ("m/c.txt", "game")]);
        let own = search(&l, "txt", Some(&["bin".to_string()]), false);
        assert_eq!((own.total_files, own.matches, own.rows.len()), (2, 0, 0));
        assert_eq!(own.exts, BTreeMap::from([("txt".to_string(), 2)]));
    }

    #[test]
    fn an_overview_names_the_biggest_first() {
        let d = Dir(std::env::temp_dir().join(format!("dl_workspace_overview_{}", std::process::id())));
        std::fs::create_dir_all(&d.0).unwrap();
        let mut files = vec![("a/b/c/big.vtex_c".to_string(), vec![0; 100]), ("a/x.vtex_c".into(), vec![0; 5]), ("readme".into(), vec![0; 50])];
        files.extend((0..9).map(|i| (format!("f{i}/s/t.txt"), vec![0; i + 1])));
        s2_vpk::write_vpk(d.0.join("x_dir.vpk"), &files).unwrap();
        let o = overview(&VpkArchive::open(d.0.join("x_dir.vpk")).unwrap());
        assert_eq!((o.files, o.bytes), (12, 200));
        let kinds: Vec<_> = o.kinds.iter().map(|k| (k.ext.as_str(), k.count, k.bytes)).collect();
        assert_eq!(kinds, [("vtex_c", 2, 105), ("", 1, 50), ("txt", 9, 45)]);
        assert_eq!((o.biggest.len(), o.folders.len()), (8, 8));
        assert_eq!(o.biggest[..2], [("a/b/c/big.vtex_c".to_string(), 100), ("readme".into(), 50)]);
        assert_eq!(o.folders[..3], [("a/b".to_string(), 1, 100), ("readme".into(), 1, 50), ("f8/s".into(), 1, 9)]);
    }

    #[test]
    fn a_file_counts_for_two_folders_at_most() {
        assert_eq!(["a/b/c/d.txt", "a/b/d.txt", "a/d.txt", "d.txt"].map(top_folder), ["a/b", "a/b", "a", "d.txt"]);
    }
}
