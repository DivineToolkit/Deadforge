//! A hero's name in every language's name file, and a hero's texts as they will be packed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dl_workspace::{Kind, View};
use s2_loc::LocFile;
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;

use crate::list::Hero;
use crate::title::title_svg;
use crate::HeroError;

/// The folder of the hero name files.
pub(crate) fn folder() -> &'static str {
    dl_data::newest().paths.localization.hero_names.as_str()
}

fn refused(path: &str, why: impl std::fmt::Display) -> HeroError {
    HeroError::NameFile { path: path.into(), why: why.to_string() }
}

/// A hero's title and name as they will be packed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeroText {
    /// The title's SVG.
    pub title: Option<String>,
    pub name: Option<String>,
    pub title_edited: bool,
    pub name_edited: bool,
}

/// The title and the English name of `hero`.
pub fn hero_text(v: &View, hero: &Hero) -> HeroText {
    let l = v.layers();
    let title = hero.titles.first().and_then(|p| v.current(p).ok()).and_then(|b| title_svg(&b));
    let files = name_files(l);
    let path = files.iter().find(|p| p.ends_with("_english.txt"));
    let token = format!("hero_{}", hero.code);
    let base = path.and_then(|p| name_bytes(l, p));
    let now = path.and_then(|p| edited_bytes(v, p)).or_else(|| base.clone());
    let value = |t: &Option<Vec<u8>>| path.zip(t.as_ref()).and_then(|(p, t)| loc_file(p, t).ok()).and_then(|f| token_value(&f, &token));
    let title_edited = hero.titles.iter().any(|t| v.edit(Kind::Texture, t).is_some());
    HeroText { title, name_edited: value(&now) != value(&base), name: value(&now), title_edited }
}

/// The folder of the game's loose text files.
fn citadel(l: &Layers) -> Option<PathBuf> {
    let of = |v: &VpkArchive| v.dir_path().parent().map(Path::to_path_buf);
    if l.opened_game() {
        of(l.top())
    } else {
        l.base().and_then(of)
    }
}

/// The name file of every language, as the game names them.
pub fn name_files(l: &Layers) -> Vec<String> {
    let mut out: BTreeSet<String> = l.search(folder()).map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".txt")).collect();
    if let Some(d) = citadel(l).and_then(|c| std::fs::read_dir(c.join(folder())).ok()) {
        out.extend(
            d.flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).filter(|n| n.ends_with(".txt")).map(|n| format!("{}{n}", folder())),
        );
    }
    out.into_iter().collect()
}

/// A name file without edits: the mod's, else the game's loose one.
pub fn name_bytes(l: &Layers, path: &str) -> Option<Vec<u8>> {
    l.read(path).ok().or_else(|| std::fs::read(citadel(l)?.join(path)).ok())
}

/// The game's own English names of the heroes by code name, whatever the mod calls them.
pub fn game_names(l: &Layers) -> BTreeMap<String, String> {
    let path = format!("{}{}", folder(), dl_data::newest().paths.localization.hero_names_english);
    let game = if l.opened_game() { Some(l.top()) } else { l.base() };
    let packed = game.and_then(|g| g.read(g.get(&path)?).ok());
    let file = packed.or_else(|| std::fs::read(citadel(l)?.join(&path)).ok());
    file.map(|b| names_in(&b)).unwrap_or_default()
}

/// The English name file as it is now.
pub fn english_names(v: &View) -> Option<Vec<u8>> {
    let path = name_files(v.layers()).into_iter().find(|p| p.ends_with("_english.txt"))?;
    edited_bytes(v, &path).or_else(|| name_bytes(v.layers(), &path))
}

fn edited_bytes(v: &View, path: &str) -> Option<Vec<u8>> {
    v.edit(Kind::Texture, path).map(|b| b.to_vec())
}

/// A name file read as the game reads it, in the language its name ends in.
fn loc_file(path: &str, bytes: &[u8]) -> Result<LocFile, HeroError> {
    let lang = s2_loc::language_of(path).unwrap_or("english");
    let options = s2_loc::Options::default().with_language(lang).with_symbols(s2_loc::Symbols::default().with_language(lang));
    LocFile::parse(bytes, &options).map_err(|e| refused(path, e))
}

/// The value the game holds for a stored name (`hero_bull`), case ignored.
fn token_value(file: &LocFile, name: &str) -> Option<String> {
    file.get(name).map(std::borrow::Cow::into_owned)
}

/// The grammar mark some languages put before a name: `#|m|#` in `#|m|#Абрамс`.
fn grammar(value: &str) -> &str {
    let end = value.strip_prefix("#|").and_then(|v| v.find("|#"));
    end.map_or("", |i| &value[..i + 4])
}

/// Space-separated `aliases` with the hero's own name swapped for `name`, else `name` added at the end.
fn search_value(aliases: &str, own: &str, name: &str) -> String {
    let word = |w: &str| {
        let whole = |i: usize| (i == 0 || aliases[..i].ends_with(' ')) && (aliases.len() == i + w.len() || aliases[i + w.len()..].starts_with(' '));
        aliases.match_indices(w).map(|(i, _)| i).find(|&i| !w.is_empty() && whole(i)).map(|i| (i, w.len()))
    };
    // A no-break space in the name is often a plain one in the aliases.
    match word(own).or_else(|| word(&own.replace('\u{a0}', " "))) {
        Some((i, len)) => format!("{}{name}{}", &aliases[..i], &aliases[i + len..]),
        None if aliases.is_empty() => name.into(),
        None => format!("{aliases} {name}"),
    }
}

/// `file` with the hero called `name`, else with `base`'s own bytes. Refuses a file the game dies on, and an edit that adds a load error.
pub fn renamed(path: &str, file: &[u8], base: &[u8], code: &str, name: Option<&str>) -> Result<Vec<u8>, HeroError> {
    let tokens = ["", "_search", "_sort"].map(|s| format!("hero_{code}{s}"));
    // The game reads nothing of a file it ignores: the English file names the hero there.
    let (Ok(base), Ok(mut f)) = (loc_file(path, base), loc_file(path, file)) else { return Ok(file.to_vec()) };
    // Any key naming the hero counts, also one past where reading stops.
    let holds = |x: &LocFile| {
        let text = match x.as_bytes() {
            [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
            b => String::from_utf8_lossy(b).into_owned(),
        }
        .to_ascii_lowercase();
        tokens.iter().any(|t| text.contains(&format!("\"{t}\"")) || text.contains(&format!("\"{t}:")))
    };
    if !holds(&base) && !holds(&f) {
        return Ok(file.to_vec());
    }
    if let Some(d) = base.fatal().or(f.fatal()) {
        return Err(refused(path, format_args!("the game stops with an error on line {} of this file", d.line)));
    }
    let old = |t: &str| token_value(&base, t);
    let main = old(&tokens[0]).or_else(|| token_value(&f, &tokens[0])).unwrap_or_default();
    let own = &main[grammar(&main).len()..];
    for (i, token) in tokens.iter().enumerate() {
        let Some(now) = token_value(&f, token) else { continue };
        let want = name.map(|n| {
            let was = old(token).unwrap_or(now);
            let mark = grammar(&was);
            let text = if i == 1 { search_value(&was[mark.len()..], own, n) } else { n.to_string() };
            format!("{mark}{text}")
        });
        let done = match want {
            Some(w) if old(token).as_deref() != Some(&w) => f.set_against(&base, token, &w),
            _ if old(token).is_some() => f.restore(&base, token),
            _ => continue,
        };
        done.map_err(|e| refused(path, format_args!("the game would not read that name as meant ({e})")))?;
    }
    Ok(f.to_bytes())
}

/// Every name file `(path, now, base)` with the hero called `name`; `None` or the English original undoes the rename.
fn renamed_all(files: &[(String, Vec<u8>, Vec<u8>)], code: &str, name: Option<&str>) -> Result<Vec<Vec<u8>>, HeroError> {
    let english = files.iter().find(|(p, ..)| p.ends_with("_english.txt")).and_then(|(p, _, b)| loc_file(p, b).ok());
    let original = english.and_then(|f| token_value(&f, &format!("hero_{code}")));
    let name = name.filter(|n| original.as_deref() != Some(*n));
    files.iter().map(|(path, now, base)| renamed(path, now, base, code, name)).collect()
}

/// A name as typed, without the room around it; refuses what no name file can hold.
pub fn typed(name: &str) -> Result<String, HeroError> {
    let name = name.trim();
    name_check(name)?;
    Ok(name.to_string())
}

/// Name files by path; no bytes for one that needs no edit.
pub type NameFiles = Vec<(String, Option<Vec<u8>>)>;

/// Every name file with the hero called `name` (`None`: what it was).
pub fn rename(v: &View, code: &str, name: Option<&str>) -> Result<NameFiles, HeroError> {
    let l = v.layers();
    let mut found = false;
    let mut files = Vec::new();
    for path in name_files(l) {
        let Some(base) = name_bytes(l, &path) else { continue };
        let now = edited_bytes(v, &path).unwrap_or_else(|| base.clone());
        found |= loc_file(&path, &now).is_ok_and(|f| f.get(&format!("hero_{code}")).is_some());
        files.push((path, now, base));
    }
    if !found {
        return Err(HeroError::Missing("the game's name files were not found: link the game VPK first"));
    }
    let made = renamed_all(&files, code, name)?;
    Ok(files.into_iter().zip(made).map(|((path, _, base), new)| (path, (new != base).then_some(new))).collect())
}

fn name_check(n: &str) -> Result<(), HeroError> {
    if n.contains("#|") {
        return Err(HeroError::Name("leave out #| marks: each language's grammar mark is kept for you"));
    }
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control() || "\"\\{}".contains(c)) {
        return Err(HeroError::Name("use a name of 1 to 40 letters, without quotes or brackets"));
    }
    Ok(())
}

/// Hero code names -> names: the tokens the game stores as `hero_<code>`, case ignored, the last value winning.
pub fn names_in(file: &[u8]) -> BTreeMap<String, String> {
    let Ok(f) = LocFile::parse(file, &s2_loc::Options::default()) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    for t in f.tokens() {
        let name = t.name.to_ascii_lowercase();
        let Some(code) = name.strip_prefix("hero_") else { continue };
        if !code.contains(':') && !code.ends_with("_search") && !code.ends_with("_sort") && !t.value.is_empty() {
            out.insert(code.to_string(), t.value.into_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// names\r\n\t\t\"hero_hornet:n\" \"Vindicta\"\r\n\t\t\"hero_hornet_sort:n\"\t\"Vindicta\" // \"x\"\r\n\t\t\"hero_bull:n\" \"Abrams\"\r\n\t}\r\n}\r\n";

    const EN: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_english.txt";
    const RU: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_russian.txt";

    fn ren(path: &str, text: &str, base: &str, code: &str, name: Option<&str>) -> String {
        String::from_utf8(renamed(path, text.as_bytes(), base.as_bytes(), code, name).unwrap()).unwrap()
    }

    fn value(text: &str, name: &str) -> Option<String> {
        token_value(&loc_file(EN, text.as_bytes()).unwrap(), name)
    }

    #[test]
    fn a_rename_touches_one_hero_and_can_be_taken_back() {
        let one = ren(EN, TEXT, TEXT, "hornet", Some("Alexandrina é"));
        assert_eq!(one, TEXT.replace("Vindicta", "Alexandrina é"));
        let two = ren(EN, &one, TEXT, "bull", Some("Bob"));
        assert_eq!(value(&two, "hero_bull").as_deref(), Some("Bob"));
        assert_eq!(ren(EN, &ren(EN, &two, TEXT, "hornet", None), TEXT, "bull", None), TEXT);
        assert_eq!(ren(EN, TEXT, TEXT, "nobody", Some("X")), TEXT);
        assert_eq!(value(TEXT, "hero_horn"), None);
        let marked = TEXT.replace("Abrams", "#|m|#Абрамс");
        let bob = ren(RU, &marked, &marked, "bull", Some("Bob"));
        assert_eq!(token_value(&loc_file(RU, bob.as_bytes()).unwrap(), "hero_bull").as_deref(), Some("#|m|#Bob"));
        assert_eq!(ren(RU, &bob, &marked, "bull", None), marked);
    }

    #[test]
    fn names_are_read_and_written_as_the_game_reads_them() {
        let text = "\u{feff}\"lang\"\r\n{\r\n\t\"Language\"\t\"english\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// \"hero_bull_search:n\" \"Fake\"\r\n\t\t\"hero_bull:n\"\r\n\t\t\t\"Ab\\\"rams\" // x\r\n\t\t\"HERO_BULL_SORT:n\" \"Abrams\"\r\n\t}\r\n}\r\n";
        assert_eq!(value(text, "hero_bull").as_deref(), Some("Ab\"rams"));
        assert_eq!(value(text, "hero_bull_search"), None);
        let bob = ren(EN, text, text, "bull", Some("Bob"));
        assert_eq!(bob, text.replace("\"Ab\\\"rams\"", "\"Bob\"").replace("\" \"Abrams\"", "\" \"Bob\""));
        assert_eq!(ren(EN, &bob, text, "bull", None), text);
    }

    #[test]
    fn names_are_looked_up_and_edited_as_the_engine_stores_them() {
        let text = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"HERO_BULL:n\" \"Old\"\r\n\t\t\"hero_bull:n\" \"A\\\\tb\"\r\n\t\t\"hero_bull_sort:n\" \"x\\ty\"\r\n\t}\r\n}\r\n";
        assert_eq!(value(text, "hero_bull").as_deref(), Some("A\\tb"));
        assert_eq!(value(text, "HERO_BULL_SORT").as_deref(), Some("x\\ty"));
        let bob = ren(EN, text, text, "bull", Some("Bob"));
        assert_eq!(bob, text.replace("\"A\\\\tb\"", "\"Bob\"").replace("\"x\\ty\"", "\"Bob\""));
        assert_eq!(ren(EN, &bob, text, "bull", None), text);
        let back = ren(EN, &bob, text, "bull", Some("A\\tb"));
        assert!(back.contains("\"hero_bull:n\" \"A\\\\tb\""), "the original name gives the original bytes: {back}");
    }

    #[test]
    fn files_the_game_would_not_read_as_meant_are_never_written() {
        let err = |path: &str, text: &[u8], name: &str| renamed(path, text, text, "bull", Some(name)).unwrap_err().to_string();
        assert!(err(EN, TEXT.as_bytes(), "#|m|#A#|f|#B").contains("LOCFAIL"), "two variants in English");
        let fatal = TEXT.replace("hero_hornet:n", "hero_hornet:N");
        let hornet = renamed(EN, fatal.as_bytes(), fatal.as_bytes(), "hornet", Some("Bob")).unwrap_err().to_string();
        assert!(hornet.contains("line 6"), "{hornet}");
        assert!(err(EN, fatal.as_bytes(), "Bob").contains("line 6"), "a hero past the fatal line");
        // A file without the hero, or one the game ignores, is left as it is.
        let other = fatal.replace("\t\t\"hero_bull:n\" \"Abrams\"\r\n", "");
        for bad in [other.as_bytes(), b"lang { }"] {
            for name in [Some("Bob"), None] {
                assert_eq!(renamed(EN, bad, bad, "bull", name).unwrap(), bad);
            }
        }
        let mut wide = vec![0xFF, 0xFE];
        wide.extend(TEXT.trim_start_matches('\u{feff}').encode_utf16().flat_map(u16::to_le_bytes));
        let bob = renamed(EN, &wide, &wide, "bull", Some("Bob")).unwrap();
        let mut want = vec![0xFF, 0xFE];
        want.extend(TEXT.trim_start_matches('\u{feff}').replace("Abrams", "Bob").encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(bob, want);
        assert_eq!(renamed(EN, &bob, &wide, "bull", None).unwrap(), wide);
    }

    fn file(lines: &[&str]) -> Vec<u8> {
        let body: String = lines.iter().map(|l| format!("\t\t{l}\r\n")).collect();
        format!("\u{feff}\"lang\"\r\n{{\r\n\t\"Tokens\"\r\n\t{{\r\n{body}\t}}\r\n}}\r\n").into_bytes()
    }

    /// Shaped like the game's own files: aliases in `_search`, grammar marks, a `_sort` reading of its own.
    fn hornet_files() -> Vec<(String, Vec<u8>)> {
        let at = |l: &str| format!("{}citadel_gc_hero_names_{l}.txt", folder());
        [
            ("english", file(&["\"hero_hornet:n\" \"Vindicta\"", "\"hero_hornet_search:n\" \"Vindicta\"", "\"hero_hornet_sort:n\" \"Vindicta\""])),
            (
                "russian",
                file(&[
                    "\"hero_hornet:n\" \"#|f|#Виндикта\"",
                    "\"hero_hornet_search:n\" \"#|f|#Виндикта Vindicta\"",
                    "\"hero_hornet_sort:n\" \"#|f|#Виндикта\"",
                ]),
            ),
            (
                "ukrainian",
                file(&[
                    "\"hero_hornet:n\" \"#|f|#Віндікта\"",
                    "\"hero_hornet_search:n\" \"#|f|#Віндікта Vindicta\"",
                    "\"hero_hornet_sort:n\" \"#|f|#Виндікта\"",
                ]),
            ),
            (
                "japanese",
                file(&[
                    "\"hero_hornet:n\" \"ヴィンディクタ\"",
                    "\"hero_hornet_search:n\" \"ヴィンディクタ ヴぃんでぃくた vindicta\"",
                    "\"hero_hornet_sort:n\" \"ヴィンディクタ\"",
                ]),
            ),
            ("italian", file(&["\"hero_hornet:n\" \"#|f|#Vindicta\"", "\"hero_hornet_search:n\" \"#|f|#Vendicatrice\""])),
            ("spanish", file(&["\"hero_hornet:n\" \"#|f|#Rey\u{a0}Rata\"", "\"hero_hornet_search:n\" \"#|f|#Rey Rata\""])),
        ]
        .into_iter()
        .map(|(l, b)| (at(l), b))
        .collect()
    }

    fn rename_all(files: &[(String, Vec<u8>)], now: &[Vec<u8>], name: Option<&str>) -> Vec<Vec<u8>> {
        let list: Vec<(String, Vec<u8>, Vec<u8>)> = files.iter().zip(now).map(|((p, b), n)| (p.clone(), n.clone(), b.clone())).collect();
        renamed_all(&list, "hornet", name).unwrap()
    }

    #[test]
    fn setting_the_english_name_back_drops_the_edit_everywhere() {
        let files = hornet_files();
        let base: Vec<Vec<u8>> = files.iter().map(|(_, b)| b.clone()).collect();
        let golden = rename_all(&files, &base, Some("Golden"));
        assert!(golden.iter().zip(&base).all(|(g, b)| g != b));
        for back in [Some("Vindicta"), None] {
            let undone = rename_all(&files, &golden, back);
            for ((path, b), u) in files.iter().zip(&undone) {
                assert!(u == b, "{back:?} leaves {path} edited: {}", String::from_utf8_lossy(u));
            }
        }
    }

    #[test]
    fn a_rename_keeps_grammar_marks_and_the_other_search_aliases() {
        let files = hornet_files();
        let base: Vec<Vec<u8>> = files.iter().map(|(_, b)| b.clone()).collect();
        let golden = rename_all(&files, &base, Some("Golden Ö"));
        let got = |i: usize, t: &str| token_value(&loc_file(&files[i].0, &golden[i]).unwrap(), &format!("hero_hornet{t}")).unwrap();
        let want = [
            ["Golden Ö", "Golden Ö", "Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Golden Ö Vindicta", "#|f|#Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Golden Ö Vindicta", "#|f|#Golden Ö"],
            ["Golden Ö", "Golden Ö ヴぃんでぃくた vindicta", "Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Vendicatrice Golden Ö", ""],
            ["#|f|#Golden Ö", "#|f|#Golden Ö", ""],
        ];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(got(i, ""), w[0], "{}", files[i].0);
            assert_eq!(got(i, "_search"), w[1], "{}", files[i].0);
            if !w[2].is_empty() {
                assert_eq!(got(i, "_sort"), w[2], "{}", files[i].0);
            }
            let f = loc_file(&files[i].0, &golden[i]).unwrap();
            assert_eq!(f.issues(), loc_file(&files[i].0, &base[i]).unwrap().issues(), "{}", files[i].0);
        }
    }

    #[test]
    fn grammar_marks_are_refused_in_a_typed_name() {
        assert!(name_check("#|f|#Bob").unwrap_err().to_string().contains("grammar"));
        assert!(name_check("Bob").is_ok());
    }

    #[test]
    fn conditions_are_read_in_the_files_language() {
        let ru = String::from_utf8(file(&["\"hero_bull:n\" \"#|m|#Бык\" [$RUSSIAN]"])).unwrap();
        assert_eq!(token_value(&loc_file(RU, ru.as_bytes()).unwrap(), "hero_bull").as_deref(), Some("#|m|#Бык"));
        assert_eq!(value(&ru, "hero_bull"), None);
    }

    #[test]
    fn hero_names_are_the_tokens_of_the_name_file() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Language\"\t\"english\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// \"hero_fake:n\" \"Nobody\"\r\n\t\t\"hero_Astro:n\" \"Holliday\"\r\n\t\t\"hero_astro_search:n\" \"Holliday\"\r\n\t\t\"hero_bull:n\"\r\n\t\t\t\"Ab\\\"rams\"\r\n\t\t\"hero_empty:n\" \"\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "Ab\"rams".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
        assert!(names_in(b"\"lang\" {").is_empty());
    }

    #[test]
    fn hero_names_are_the_stored_tokens_last_one_winning() {
        let file = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_astro:n\" \"Old\"\r\n\t\t\"HERO_ASTRO:n\" \"Holliday\"\r\n\t\t\"hero_bull\" \"A\\tb\"\r\n\t\t\"hero_bull:f\" \"Not a name\"\r\n\t\t\"Steam_RP_hero_bull\" \"Playing\"\r\n\t}\r\n}\r\n";
        let want = BTreeMap::from([("astro".to_string(), "Holliday".to_string()), ("bull".to_string(), "A\\tb".to_string())]);
        assert_eq!(names_in(file.as_bytes()), want);
    }
}
