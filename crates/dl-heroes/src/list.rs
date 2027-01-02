//! What the game shows for a hero.

use s2_kv3::Value;
use s2_panorama::link::{game_file, resolve, style_urls, NamedPaths};
use s2_panorama::style::{ItemKind, Sheet};
use s2_vpk::Layers;
use serde::Serialize;

use crate::{unread, HeroError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Picture {
    /// `tile`, `background`, `card`, `card_critical`, `card_gloat`, `small`, `minimap`, `gun` or `ability`.
    pub role: String,
    pub path: String,
    /// The code of the ability the picture is of.
    pub ability: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hero {
    pub code: String,
    /// The opened mod has files of this hero.
    pub in_mod: bool,
    /// Title files: the English one, then the one for other languages.
    pub titles: Vec<String>,
    pub pictures: Vec<Picture>,
    /// The model the game shows of it, when the game or the mod has that file.
    pub model: Option<String>,
}

/// The game file a link names, as the engine resolves it: `file://{images}/heroes/hornet_sm.png` ->
/// `panorama/images/heroes/hornet_sm_png.vtex_c`.
fn game_path(text: &str) -> Option<String> {
    let path = resolve(text, &NamedPaths::game()).ok()?;
    Some(game_file(&path).to_ascii_lowercase())
}

/// The values of a compiled script.
pub fn vdata(l: &Layers, path: &str) -> Result<Value, HeroError> {
    let b = l.read(path).map_err(|e| unread(path, e))?;
    s2_resource::kv3::data_document(&b, Default::default()).map(|d| d.to_value()).map_err(|e| unread(path, e))
}

/// The first text under `key`, at any depth.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    if let Some(o) = v.as_object() {
        return v.get(key).and_then(Value::as_str).or_else(|| o.iter().find_map(|(_, x)| find(x, key)));
    }
    None
}

/// The picture the `background-image` of `.hero_x #CustomHeroBackground #HeroBackground` names; the last one wins, as in the cascade.
fn background(styles: &Sheet<'_>, code: &str) -> Option<String> {
    let selector = format!(".hero_{code} #CustomHeroBackground #HeroBackground");
    let (_, _, d) = styles
        .declarations()
        .filter(|(i, b, d)| {
            styles.items()[*i].kind == ItemKind::Rule && styles.get(&b.selector) == selector && styles.get(&d.name).eq_ignore_ascii_case("background-image")
        })
        .last()?;
    style_urls(styles.get(&d.value)).first().and_then(|u| game_path(u.text))
}

/// The heroes the select screen shows.
pub fn heroes(l: &Layers) -> Result<Vec<Hero>, HeroError> {
    let p = &dl_data::newest().paths;
    let all = vdata(l, &p.scripts.heroes)?;
    let abilities = vdata(l, &p.scripts.abilities).ok();
    let styles = l.search(&format!("/{}", p.panorama.hero_background)).next().and_then(|(_, e)| l.read(e.path()).ok()).unwrap_or_default();
    // A style the engine cannot load names no background.
    let file = s2_panorama::File::parse(&styles, s2_panorama::Kind::Style).ok();
    let styles = file.as_ref().and_then(|f| f.style().ok());
    let mut out = Vec::new();
    for (key, h) in all.as_object().unwrap_or_default() {
        let Some(code) = key.strip_prefix("hero_") else { continue };
        let there = |link: Option<&str>| link.and_then(game_path).filter(|p| l.contains(p));
        let titles: Vec<String> = ["m_strLogoImageEnglish", "m_strLogoImageLocalized"].iter().filter_map(|k| there(find(h, k))).collect();
        let mut pictures = Vec::new();
        let mut add_of = |role: &str, path: Option<String>, ability: Option<&str>| {
            if let Some(path) = path.filter(|p| p.ends_with(".vtex_c")) {
                pictures.push(Picture { role: role.into(), path, ability: ability.map(Into::into) });
            }
        };
        let mut add = |role: &str, path: Option<String>| add_of(role, path, None);
        add("tile", there(find(h, "m_strTopBarVertical")));
        add("background", styles.as_ref().and_then(|s| background(s, code)).filter(|p| l.contains(p)));
        add("card", there(find(h, "m_strIconHeroCard")));
        for (role, k) in [
            ("card_critical", "m_strIconHeroCardCritical"),
            ("card_gloat", "m_strIconHeroCardGloat"),
            ("small", "m_strIconImageSmall"),
            ("minimap", "m_strMinimapImage"),
            ("gun", "m_strWeaponImage"),
        ] {
            add(role, there(find(h, k)));
        }
        if let (Some(bound), Some(a)) = (h.get("m_mapBoundAbilities"), &abilities) {
            for n in 1..=4 {
                let name = bound.get(&format!("ESlot_Signature_{n}")).and_then(Value::as_str);
                add_of("ability", there(name.and_then(|n| a.get(n)).and_then(|x| find(x, "m_strAbilityImage"))), name);
            }
        }
        if titles.is_empty() || code == "testhero" {
            continue; // not out yet: the select screen does not show them
        }
        // Written as `resource:"models/x.vmdl"` too.
        let model = find(h, "m_strModelName").map(|m| format!("{}_c", m.rsplit(':').next().unwrap_or(m).trim_matches('"')));
        let model = model.filter(|m| l.contains(m));
        let folder = find(h, "m_strModelName").and_then(|m| m.rsplit_once('/')).map(|(d, _)| format!("{d}/"));
        let own = |p: &str| l.top().get(p).is_some();
        let in_mod = !l.opened_game()
            && (titles.iter().any(|t| own(t))
                || pictures.iter().any(|p| own(&p.path))
                || folder.is_some_and(|d| l.top().entries().iter().any(|e| e.path().starts_with(&d))));
        out.push(Hero { code: code.into(), in_mod, titles, pictures, model });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::name_files;
    use crate::title::tests::like_the_game;
    use crate::title::{plain_svg, title_file, title_svg};
    use s2_vpk::VpkArchive;

    #[test]
    fn links_become_game_paths() {
        assert_eq!(game_path("file://{images}/heroes/hornet_sm.png").unwrap(), "panorama/images/heroes/hornet_sm_png.vtex_c");
        assert_eq!(game_path("file://{images}/heroes/hero_names/vindicta.svg").unwrap(), "panorama/images/heroes/hero_names/vindicta.vsvg_c");
        assert!(game_path("").is_none());
        // As the engine resolves them: other names, `..`, case, compiled names.
        assert_eq!(game_path("file://{resources}/images/a/../b.PNG").unwrap(), "panorama/images/b_png.vtex_c");
        assert_eq!(game_path("s2r://panorama/images/heroes/x_psd.vtex").unwrap(), "panorama/images/heroes/x_psd.vtex_c");
        assert!(game_path("file://{nowhere}/a.png").is_none());
    }

    #[test]
    fn the_background_is_the_rules_own_background_image() {
        let css = ".hero_haze #CustomHeroBackground #HeroBackground {opacity-mask: url(\"s2r://panorama/images/m_psd.vtex\");background-image: url(\"s2r://panorama/images/heroes/backgrounds/haze_bg_psd.vtex\");}";
        let styles = Sheet::scan(css).unwrap();
        assert_eq!(background(&styles, "haze").as_deref(), Some("panorama/images/heroes/backgrounds/haze_bg_psd.vtex_c"));
        assert_eq!(background(&styles, "bull"), None);
    }

    #[test]
    fn a_later_background_wins() {
        let rule = |p: &str| format!(".hero_haze #CustomHeroBackground #HeroBackground {{background-image: url(\"s2r://panorama/images/{p}_psd.vtex\");}}");
        let css = format!("{}.other {{background-image: url(\"s2r://panorama/images/x_psd.vtex\");}}{}", rule("a"), rule("b"));
        assert_eq!(background(&Sheet::scan(&css).unwrap(), "haze").as_deref(), Some("panorama/images/b_psd.vtex_c"));
        let twice = ".hero_haze #CustomHeroBackground #HeroBackground {background-image: url(\"s2r://panorama/images/a_psd.vtex\");background-image: url(\"s2r://panorama/images/c_psd.vtex\");}";
        assert_eq!(background(&Sheet::scan(twice).unwrap(), "haze").as_deref(), Some("panorama/images/c_psd.vtex_c"));
    }

    /// Every title survives a rebuild byte for byte, and heroes have their parts.
    #[test]
    #[ignore = "reads the installed game"]
    fn the_real_game_round_trips() {
        let l = Layers::new(VpkArchive::open(s2_testkit::Corpus::open().expect("the game").install().game_vpk()).unwrap(), None);
        let list = heroes(&l).unwrap();
        for p in list.iter().flat_map(|h| &h.titles) {
            let b = l.read(p).unwrap();
            let svg = title_svg(&b).unwrap();
            assert!(title_file(&b, &svg).unwrap() == b, "{p}");
            // And the game's titles, sent out and back in, stay titles.
            assert!(like_the_game(&plain_svg(&svg).unwrap_or_else(|e| panic!("{p}: {e}"))), "{p}");
        }
        let parts = |h: &Hero, r: &str| h.pictures.iter().filter(|p| p.role == r).count();
        assert!(list.len() > 30);
        assert!(list.iter().all(|h| h.model.is_some()));
        for h in &list {
            assert_eq!((h.titles.len(), parts(h, "tile"), parts(h, "background"), parts(h, "card"), parts(h, "ability")), (2, 1, 1, 1, 4), "{}", h.code);
        }
        assert!(name_files(&l).len() > 20);
    }
}
