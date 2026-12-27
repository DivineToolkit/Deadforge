//! The hero select screen: a hero's pictures, title and name.
//! Changes are kept with the image edits, so undo, save and packing need nothing special.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use dl_heroes::list::{self, Hero};
use dl_heroes::names::{self, HeroText};
use dl_heroes::text::{self, Font};
use dl_heroes::{title, HeroError};
use s2_vpk::Layers;
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::{AppError, ErrorKind};
use super::jobs::run_blocking;
use super::{held, open_archive, view, AppState, TexEdit};

pub(crate) use dl_heroes::edit_count;
pub(crate) use dl_heroes::list::vdata;
pub(crate) use dl_heroes::names::english_names;
#[cfg(test)]
pub(crate) use dl_heroes::{
    names::{name_bytes, name_files, renamed},
    title::{plain_svg, title_file},
};

/// Read once for an opened VPK.
pub type Cached = Mutex<Option<(Arc<Layers>, Arc<Vec<Hero>>)>>;

impl From<HeroError> for AppError {
    fn from(e: HeroError) -> AppError {
        use HeroError as E;
        let kind = match &e {
            E::File { .. } | E::Donor(_) => ErrorKind::Internal,
            E::Title(_) | E::Name(_) => ErrorKind::UserMistake,
            _ => ErrorKind::Refused,
        };
        AppError::new(kind, e.to_string())
    }
}

fn hero_list(state: &State<AppState>) -> Result<Arc<Vec<Hero>>, AppError> {
    let l = open_archive(state)?;
    if let Some((of, list)) = &*held(&state.select) {
        if Arc::ptr_eq(of, &l) {
            return Ok(list.clone());
        }
    }
    let list = Arc::new(list::heroes(&l)?);
    *held(&state.select) = Some((l, list.clone()));
    Ok(list)
}

/// Code names of the heroes the select screen shows; none when the game's lists cannot be read.
pub(crate) fn hero_codes(state: &State<AppState>) -> BTreeSet<String> {
    hero_list(state).map(|l| l.iter().map(|h| h.code.clone()).collect()).unwrap_or_default()
}

fn hero(state: &State<AppState>, code: &str) -> Result<Hero, AppError> {
    Ok(hero_list(state)?.iter().find(|h| h.code == code).cloned().ok_or_else(|| HeroError::Unknown(code.into()))?)
}

#[tauri::command]
pub async fn select_heroes<R: Runtime>(app: AppHandle<R>) -> Result<Vec<Hero>, AppError> {
    run_blocking(move || hero_list(&app.state()).map(|l| l.to_vec())).await
}

#[tauri::command]
pub async fn select_text<R: Runtime>(app: AppHandle<R>, code: String) -> Result<HeroText, AppError> {
    run_blocking(move || {
        let state = app.state();
        let h = hero(&state, &code)?;
        Ok::<_, AppError>(names::hero_text(&view(&state)?, &h))
    })
    .await
}

/// Use `svg` (its text) as the hero's title. The game shows it in English, German, Czech,
/// Indonesian, Thai and Japanese. In other languages it looks for a picture made for that
/// language, has none, and writes the hero's name instead.
#[tauri::command]
pub async fn hero_title_set<R: Runtime>(app: AppHandle<R>, code: String, svg: String) -> Result<(), AppError> {
    run_blocking(move || set_title(&app.state(), &code, &svg)).await
}

fn set_title(state: &State<AppState>, code: &str, svg: &str) -> Result<(), AppError> {
    let of = state.mod_no();
    let svg = title::plain_svg(svg)?;
    let h = hero(state, code)?;
    let l = open_archive(state)?;
    let made = title::titled(&l, &h, &svg)?;
    Ok(super::put(state, of, |e| e.tex_edits.extend(made.into_iter().map(|(p, bytes)| (p, TexEdit::new(bytes.into(), 0.0)))))?)
}

#[tauri::command]
pub async fn svg_read(path: String) -> Result<String, AppError> {
    run_blocking(move || title::read_svg(&path)).await
}

/// Fonts installed on this computer.
#[tauri::command]
pub async fn title_fonts() -> Result<Vec<Font>, AppError> {
    run_blocking(|| Ok::<_, AppError>(text::installed())).await
}

#[tauri::command]
pub async fn title_draw(text: String, font: String, index: u32, color: String, spacing: f32) -> Result<String, AppError> {
    run_blocking(move || text::draw(&font, index, &text, &color, spacing)).await
}

/// Call the hero `name` in every language (`None`: what it was).
#[tauri::command]
pub async fn hero_name_set<R: Runtime>(app: AppHandle<R>, code: String, name: Option<String>) -> Result<(), AppError> {
    run_blocking(move || set_name(&app.state(), &code, name.as_deref())).await
}

fn set_name(state: &State<AppState>, code: &str, name: Option<&str>) -> Result<(), AppError> {
    let name = name.map(names::typed).transpose()?;
    let of = state.mod_no();
    let made = names::rename(&view(state)?, code, name.as_deref())?;
    Ok(super::put(state, of, |e| {
        for (path, new) in made {
            match new {
                Some(b) => e.tex_edits.insert(path, TexEdit::new(b.into(), 0.0)),
                None => e.tex_edits.remove(&path),
            };
        }
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{edit, error, open, Files};
    use serde_json::{json, Value};

    const SVG: &str = "<svg viewBox=\"0 0 9 9\" xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0H9V9Z\"/></svg>";
    const TITLE: &str = "panorama/images/heroes/hero_names/doc.vsvg_c";

    fn resource(data: Vec<u8>) -> Vec<u8> {
        let mut buf = s2_resource::ResourceBuf::new(0);
        buf.push(s2_resource::FourCC::DATA, data).unwrap();
        buf.encode()
    }

    /// The app with a mod open over a game of one hero, Doc.
    fn with_doc(f: &Files) -> Harness {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Value as V, Version};
        let object = |k: &str, v: V| V::Object(vec![(k.into(), v)]);
        let heroes = object("hero_doc", object("m_strLogoImageEnglish", V::String("file://{images}/heroes/hero_names/doc.svg".into())));
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::None, dict_id: 0 };
        let heroes = Document::new(header, Node::from_value(&heroes, Version::V5).unwrap()).encode().unwrap();
        let paths = &dl_data::newest().paths;
        f.game(vec![(paths.scripts.heroes.clone(), resource(heroes)), (TITLE.into(), resource(s2_panorama::Data::vector_image("<svg/>", 0).to_bytes()))]);
        let dir = f.citadel().join(&paths.localization.hero_names);
        std::fs::create_dir_all(&dir).unwrap();
        let names = "\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"hero_doc:n\" \"Doc\"\r\n\t}\r\n}\r\n";
        std::fs::write(dir.join(&paths.localization.hero_names_english), names).unwrap();
        let h = Harness::new();
        open(&h, f, &f.a_mod("one_dir.vpk"));
        h
    }

    #[test]
    fn a_title_and_a_name_are_set_and_taken_back() {
        let f = Files::new();
        let h = with_doc(&f);
        assert_eq!(h.call("select_heroes", json!({})).ok(), &json!([{ "code": "doc", "in_mod": false, "titles": [TITLE], "pictures": [] }]));
        let text = || h.call("select_text", json!({ "code": "doc" })).ok().clone();
        let was = json!({ "title": "<svg/>", "name": "Doc", "title_edited": false, "name_edited": false });
        assert_eq!(text(), was);
        assert_eq!(edit(&h, "hero_title_set", json!({ "code": "doc", "svg": SVG })).ok(), &Value::Null);
        assert_eq!(edit(&h, "hero_name_set", json!({ "code": "doc", "name": " Bob " })).ok(), &Value::Null);
        let now = json!({ "title": plain_svg(SVG).unwrap(), "name": "Bob", "title_edited": true, "name_edited": true });
        assert_eq!(text(), now);
        assert_eq!(edit(&h, "hero_name_set", json!({ "code": "doc", "name": null })).ok(), &Value::Null);
        assert_eq!((&text()["name"], &text()["name_edited"]), (&json!("Doc"), &json!(false)));
        h.call("undo", json!({})).ok();
        assert_eq!(text(), now);
        h.call("undo", json!({})).ok();
        h.call("undo", json!({})).ok();
        assert_eq!(text(), was);
    }

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let (closed, h) = (Harness::new(), with_doc(&f));
        let said = |h: &Harness, cmd: &str, args: Value| error(h.call(cmd, args));
        assert_eq!(said(&closed, "select_heroes", json!({})), "no VPK open");
        assert_eq!(said(&closed, "select_text", json!({ "code": "doc" })), "no VPK open");
        assert_eq!(said(&closed, "hero_title_set", json!({ "code": "doc", "svg": SVG })), "no VPK open");
        assert_eq!(said(&closed, "hero_name_set", json!({ "code": "doc", "name": "Bob" })), "no VPK open");
        assert_eq!(said(&h, "select_text", json!({ "code": "x" })), "no hero called x");
        // What was typed is looked at first, also with nothing open.
        assert_eq!(said(&closed, "hero_title_set", json!({ "code": "x", "svg": "hello" })), "that is not an SVG picture");
        let bad_name = "use a name of 1 to 40 letters, without quotes or brackets";
        assert_eq!(said(&closed, "hero_name_set", json!({ "code": "x", "name": " " })), bad_name);
        let none = "the game's name files were not found: link the game VPK first";
        assert_eq!(said(&h, "hero_name_set", json!({ "code": "x", "name": "Bob" })), none);
    }

    #[test]
    fn drawings_and_fonts_are_read_from_files() {
        let f = Files::new();
        let h = Harness::new();
        let file = |name: &str, bytes: &[u8]| {
            let p = f.0.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        assert_eq!(h.call("svg_read", json!({ "path": file("a.svg", SVG.as_bytes()) })).ok(), &json!(plain_svg(SVG).unwrap()));
        assert_eq!(error(h.call("svg_read", json!({ "path": file("b.svg", &[0xFF]) }))), "that SVG is not plain text");
        let gone = f.0.join("gone.svg");
        assert!(error(h.call("svg_read", json!({ "path": gone }))).starts_with(&format!("{}: ", gone.display())));

        let font = file("a.ttf", b"no font");
        let draw = |font: &std::path::Path, text: &str, color: &str| {
            h.call("title_draw", json!({ "text": text, "font": font, "index": 0, "color": color, "spacing": 0.0 }))
        };
        assert_eq!(error(draw(&font, " ", "#ffffff")), "type a title of 1 to 40 letters");
        assert_eq!(error(draw(&font, "Bob", "red")), "bad color");
        assert!(error(draw(&font, "Bob", "#ffffff")).starts_with("can't read that font: "));
        assert!(error(draw(&gone, "Bob", "#ffffff")).starts_with(&format!("{}: ", gone.display())));
        let fonts = h.call("title_fonts", json!({}));
        if let Some(first) = fonts.ok().as_array().unwrap().iter().find(|x| x["name"] == "Arial") {
            assert_eq!(first["index"], 0);
            let drawn = draw(std::path::Path::new(first["path"].as_str().unwrap()), "Bob", "#ffffff");
            assert!(drawn.ok().as_str().unwrap().starts_with("<svg width="));
        }
    }
}
