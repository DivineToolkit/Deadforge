use std::path::PathBuf;
use std::sync::Arc;

use dl_workspace::{Kind, View};
use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
use s2_resource::{FourCC, ResourceBuf};
use s2_vpk::{write_vpk, Layers, VpkArchive};

use super::*;
use crate::title::{plain_svg, titled};

const EN: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_english.txt";
const DE: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_german.txt";
const TITLE: &str = "panorama/images/heroes/hero_names/doc.vsvg_c";
const OTHER_TITLE: &str = "panorama/images/heroes/hero_names/doc_localized.vsvg_c";
const CARD: &str = "panorama/images/heroes/doc_card_psd.vtex_c";
const OLD: &str = "<svg/>";
const NEW: &str = "<svg viewBox=\"0 0 9 9\" xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0H9V9Z\"/></svg>";

fn object(members: &[(&str, Value)]) -> Value {
    Value::Object(members.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn resource(data: Vec<u8>) -> Vec<u8> {
    let mut buf = ResourceBuf::new(0);
    buf.push(FourCC::DATA, data).unwrap();
    buf.encode()
}

fn script(v: &Value) -> Vec<u8> {
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    resource(Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap())
}

fn names_file(name: &str) -> Vec<u8> {
    format!("\"lang\"\r\n{{\r\n\t\"Tokens\"\r\n\t{{\r\n\t\t\"hero_doc:n\" \"{name}\"\r\n\t}}\r\n}}\r\n").into_bytes()
}

/// A game of one hero who is out and one who is not, and a mod over it; gone when dropped.
struct Game(PathBuf, Arc<Layers>);

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game(test: &str, in_mod: &str) -> Game {
    let dir = std::env::temp_dir().join(format!("dl-heroes-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("citadel/addons")).unwrap();
    // The names lie beside the archive, as the game has them.
    for (path, name) in [(EN, "Doc"), (DE, "#|m|#Doktor")] {
        let path = dir.join("citadel").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, names_file(name)).unwrap();
    }
    let link = |s: &str| Value::String(format!("file://{{images}}/heroes/{s}"));
    let doc = object(&[
        ("m_strLogoImageEnglish", link("hero_names/doc.svg")),
        ("m_strLogoImageLocalized", link("hero_names/doc_localized.svg")),
        ("m_strIconHeroCard", link("doc_card.psd")),
        ("m_strMinimapImage", link("gone.psd")),
        ("m_strModelName", Value::String("models/heroes/Doc/doc.vmdl".into())),
        ("m_mapBoundAbilities", object(&[("ESlot_Signature_2", Value::String("cut".into()))])),
    ]);
    let heroes = object(&[("generic", Value::Int(1)), ("hero_doc", doc), ("hero_later", object(&[("m_strIconHeroCard", link("doc_card.psd"))]))]);
    let abilities = object(&[("cut", object(&[("m_strAbilityImage", link("doc_card.psd"))]))]);
    let title = || resource(s2_panorama::Data::vector_image(OLD, 0).to_bytes());
    let files = vec![
        ("scripts/heroes.vdata_c".to_string(), script(&heroes)),
        ("scripts/abilities.vdata_c".to_string(), script(&abilities)),
        (TITLE.to_string(), title()),
        (OTHER_TITLE.to_string(), title()),
        (CARD.to_string(), b"card".to_vec()),
    ];
    let (pak, one) = (dir.join("citadel/pak01_dir.vpk"), dir.join("citadel/addons/one_dir.vpk"));
    write_vpk(&pak, &files).unwrap();
    write_vpk(&one, &[(in_mod.to_string(), b"mod".to_vec())]).unwrap();
    let layers = Layers::new(VpkArchive::open(&one).unwrap(), Some(VpkArchive::open(&pak).unwrap()));
    Game(dir, Arc::new(layers))
}

#[test]
fn a_hero_who_is_out_is_listed_with_the_files_that_are_there() {
    let g = game("list", "sounds/x.vsnd_c");
    let all = list::heroes(&g.1).unwrap();
    assert_eq!(all.iter().map(|h| h.code.as_str()).collect::<Vec<_>>(), ["doc"]);
    assert_eq!(all[0].titles, [TITLE, OTHER_TITLE]);
    let pictures: Vec<_> = all[0].pictures.iter().map(|p| (p.role.as_str(), p.path.as_str(), p.ability.as_deref())).collect();
    assert_eq!(pictures, [("card", CARD, None), ("ability", CARD, Some("cut"))]);
    assert!(!all[0].in_mod);
    assert_eq!(all[0].model, None, "the game has no such file");
    let theirs = game("theirs", "models/heroes/doc/body.vmat_c");
    assert!(list::heroes(&theirs.1).unwrap()[0].in_mod);
    let model = game("model", "models/heroes/doc/doc.vmdl_c");
    assert_eq!(list::heroes(&model.1).unwrap()[0].model.as_deref(), Some("models/heroes/doc/doc.vmdl_c"));
}

#[test]
fn a_script_that_is_not_there_is_named() {
    let g = game("script", "a.txt");
    let e = list::vdata(&g.1, "scripts/none.vdata_c").unwrap_err();
    assert!(matches!(&e, HeroError::File { path, .. } if path == "scripts/none.vdata_c"));
    assert!(e.to_string().starts_with("scripts/none.vdata_c: "), "{e}");
}

#[test]
fn a_title_and_a_name_are_edits_until_they_are_what_they_were() {
    let g = game("edits", "a.txt");
    let hero = list::heroes(&g.1).unwrap().remove(0);
    let v = View::new(g.1.clone());
    let was = names::hero_text(&v, &hero);
    assert_eq!(was, names::HeroText { title: Some(OLD.into()), name: Some("Doc".into()), title_edited: false, name_edited: false });

    let svg = plain_svg(NEW).unwrap();
    let titles = titled(&g.1, &hero, &svg).unwrap();
    assert_eq!(titles.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), [TITLE, OTHER_TITLE]);
    let made = names::rename(&v, "doc", Some("Bob")).unwrap();
    assert_eq!(made.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), [EN, DE]);
    let made = made.into_iter().map(|(p, b)| (p, b.unwrap()));
    let v = v.with(Kind::Texture, titles.into_iter().chain(made).map(|(p, b)| (p, b.into())));
    let now = names::hero_text(&v, &hero);
    assert_eq!(now, names::HeroText { title: Some(svg), name: Some("Bob".into()), title_edited: true, name_edited: true });
    let german = String::from_utf8(v.current(DE).unwrap().to_vec()).unwrap();
    assert!(german.contains("\"#|m|#Bob\""), "{german}");

    for back in [Some("Doc"), None] {
        assert_eq!(names::rename(&v, "doc", back).unwrap(), [(EN.to_string(), None), (DE.to_string(), None)], "{back:?}");
    }
}

#[test]
fn what_cannot_be_changed_is_said() {
    let g = game("refused", "a.txt");
    let bare = list::Hero { code: "x".into(), in_mod: false, titles: vec![], pictures: vec![], model: None };
    assert_eq!(titled(&g.1, &bare, OLD).unwrap_err().to_string(), "the game has no title picture for this hero");
    let v = View::new(g.1.clone());
    assert_eq!(names::rename(&v, "nobody", Some("Bob")).unwrap_err().to_string(), "the game's name files were not found: link the game VPK first");
    assert_eq!(names::typed("  Bob ").unwrap(), "Bob");
    assert_eq!(names::typed(" ").unwrap_err().to_string(), "use a name of 1 to 40 letters, without quotes or brackets");
    assert_eq!(HeroError::Unknown("x".into()).to_string(), "no hero called x");
}

#[test]
fn a_rename_and_a_title_count_once_each() {
    let p = ["english", "german"].map(|l| format!("{}citadel_gc_hero_names_{l}.txt", names::folder())).into_iter();
    let p: Vec<String> = p.chain(["a/b.vsvg_c", "a/b_localized.vsvg_c", "a/c_psd.vtex_c"].map(String::from)).collect();
    assert_eq!(edit_count(p.iter()), 3);
}
